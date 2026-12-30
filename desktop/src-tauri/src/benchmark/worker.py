"""Run a local, single-prompt benchmark with an installed Python ML runtime."""
import json
import sys
import time

runtime, path, mode, count, prompt = sys.argv[1:]
count = int(count)

if runtime == "mlx":
    import mlx.core as mx
    from mlx_lm import load, stream_generate

    mx.set_default_device(mx.gpu if mode == "gpu" else mx.cpu)
    mx.random.seed(42)
    mx.reset_peak_memory()
    started = time.perf_counter()
    model, tokenizer = load(path, tokenizer_config={"trust_remote_code": False})
    load_ms = 1000 * (time.perf_counter() - started)
    response = None
    for response in stream_generate(model, tokenizer, prompt, max_tokens=count):
        pass
    if response is None or response.generation_tokens < 1:
        raise RuntimeError("The model generated no tokens")
    result = {
        "load_ms": load_ms,
        "tokens_per_second": response.generation_tps,
        "generated_tokens": response.generation_tokens,
        "throughput_kind": "decode",
        "gpu_peak_bytes": mx.get_peak_memory() if mode == "gpu" else None,
        "gpu_peak_source": "MLX allocator peak (unified memory)" if mode == "gpu" else None,
    }
elif runtime == "transformers":
    import torch
    from transformers import AutoModelForCausalLM, AutoTokenizer

    device = "cpu"
    if mode == "gpu":
        if torch.cuda.is_available():
            device = "cuda"
            torch.cuda.reset_peak_memory_stats()
        elif torch.backends.mps.is_available():
            device = "mps"
        else:
            raise RuntimeError("No CUDA or MPS device is available in this Python environment")
    torch.manual_seed(42)

    def synchronize():
        if device == "cuda":
            torch.cuda.synchronize()
        elif device == "mps":
            torch.mps.synchronize()

    started = time.perf_counter()
    tokenizer = AutoTokenizer.from_pretrained(path, local_files_only=True, trust_remote_code=False)
    model = AutoModelForCausalLM.from_pretrained(
        path, local_files_only=True, trust_remote_code=False,
        use_safetensors=True, torch_dtype="auto",
    ).to(device).eval()
    synchronize()
    load_ms = 1000 * (time.perf_counter() - started)
    inputs = tokenizer(prompt, return_tensors="pt", return_token_type_ids=False).to(device)
    synchronize()
    started = time.perf_counter()
    with torch.inference_mode():
        generated = model.generate(**inputs, max_new_tokens=count, do_sample=False)
    synchronize()
    elapsed = time.perf_counter() - started
    tokens = generated.shape[-1] - inputs["input_ids"].shape[-1]
    if tokens < 1:
        raise RuntimeError("The model generated no tokens")
    result = {
        "load_ms": load_ms,
        "tokens_per_second": tokens / elapsed,
        "generated_tokens": tokens,
        "throughput_kind": "prompt_and_generation",
        "gpu_peak_bytes": torch.cuda.max_memory_reserved() if device == "cuda" else None,
        "gpu_peak_source": "PyTorch CUDA allocator peak reserved" if device == "cuda" else None,
    }
else:
    raise RuntimeError("Unknown benchmark runtime")

print("UMA_BENCHMARK " + json.dumps(result, allow_nan=False), flush=True)
