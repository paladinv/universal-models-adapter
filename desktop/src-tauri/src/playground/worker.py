"""Streaming local text generation in a selected, installed Python runtime."""
import json
import queue
import sys
import threading

runtime, path, mode = sys.argv[1:]
request = json.load(sys.stdin)
messages = request["messages"]
max_tokens = request["max_tokens"]


def emit(kind, **fields):
    print("UMA_CHAT " + json.dumps({"type": kind, **fields}), flush=True)


def prompt_for(tokenizer):
    if getattr(tokenizer, "chat_template", None):
        return tokenizer.apply_chat_template(
            messages, tokenize=False, add_generation_prompt=True
        )
    # Base checkpoints without a chat template can still receive a text transcript.
    parts = [
        f"{'User' if message['role'] == 'user' else 'Assistant'}: {message['content']}"
        for message in messages
    ]
    return "\n\n".join(parts) + "\n\nAssistant:"


if runtime == "mlx":
    import mlx.core as mx
    from mlx_lm import load, stream_generate

    mx.set_default_device(mx.gpu if mode == "gpu" else mx.cpu)
    model, tokenizer = load(path, tokenizer_config={"trust_remote_code": False})
    prompt = prompt_for(tokenizer)
    emit("phase", message="Generating response")
    for response in stream_generate(model, tokenizer, prompt, max_tokens=max_tokens):
        if response.text:
            emit("delta", text=response.text)
elif runtime == "transformers":
    import torch
    from transformers import AutoModelForCausalLM, AutoTokenizer, TextIteratorStreamer

    device = "cpu"
    if mode == "gpu":
        if torch.cuda.is_available():
            device = "cuda"
        elif torch.backends.mps.is_available():
            device = "mps"
        else:
            raise RuntimeError("No CUDA or MPS device is available in this Python environment")
    tokenizer = AutoTokenizer.from_pretrained(path, local_files_only=True, trust_remote_code=False)
    model = AutoModelForCausalLM.from_pretrained(
        path, local_files_only=True, trust_remote_code=False,
        use_safetensors=True, torch_dtype="auto",
    ).to(device).eval()
    prompt = prompt_for(tokenizer)
    inputs = tokenizer(
        prompt, return_tensors="pt", return_token_type_ids=False,
        add_special_tokens=not bool(getattr(tokenizer, "chat_template", None)),
    ).to(device)
    maximum = getattr(model.config, "max_position_embeddings", None)
    if isinstance(maximum, int) and inputs["input_ids"].shape[-1] + max_tokens > maximum:
        raise RuntimeError("Conversation and requested output exceed the model's context window. Start a new chat or reduce the output limit.")
    streamer = TextIteratorStreamer(tokenizer, skip_prompt=True, skip_special_tokens=True, timeout=0.25)
    errors = queue.Queue()

    def generate():
        try:
            with torch.inference_mode():
                model.generate(**inputs, streamer=streamer, max_new_tokens=max_tokens, do_sample=False)
        except BaseException as error:
            errors.put(error)
            streamer.end()

    emit("phase", message="Generating response")
    worker = threading.Thread(target=generate, daemon=True)
    worker.start()
    iterator = iter(streamer)
    while True:
        try:
            text = next(iterator)
        except queue.Empty:
            if errors.empty():
                continue
            break
        except StopIteration:
            break
        if text:
            emit("delta", text=text)
    worker.join()
    if not errors.empty():
        raise errors.get()
else:
    raise RuntimeError("Unknown local generation runtime")

emit("done")
