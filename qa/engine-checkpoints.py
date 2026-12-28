"""Generate a deterministic small checkpoint and exercise installed inference runtimes."""
import argparse
import json
from pathlib import Path


def prepare(root):
    import torch
    from tokenizers import Tokenizer
    from tokenizers.models import WordLevel
    from tokenizers.pre_tokenizers import Whitespace
    from transformers import LlamaConfig, LlamaForCausalLM, PreTrainedTokenizerFast

    torch.manual_seed(17)
    root = Path(root)
    (root / "transformers").mkdir(parents=True)
    words = ["[PAD]", "[UNK]", "<s>", "</s>", "Once", "upon", "a", "time", "the", "rabbit"]
    words.extend(f"word{index}" for index in range(len(words), 128))
    tokenizer = Tokenizer(WordLevel({word: index for index, word in enumerate(words)}, unk_token="[UNK]"))
    tokenizer.pre_tokenizer = Whitespace()
    fast = PreTrainedTokenizerFast(
        tokenizer_object=tokenizer, pad_token="[PAD]", unk_token="[UNK]", bos_token="<s>", eos_token="</s>"
    )
    fast.save_pretrained(root / "transformers")
    config = LlamaConfig(
        vocab_size=128, hidden_size=64, intermediate_size=128,
        num_hidden_layers=2, num_attention_heads=4, num_key_value_heads=4,
        max_position_embeddings=128, bos_token_id=2, eos_token_id=3, pad_token_id=0,
    )
    LlamaForCausalLM(config).save_pretrained(root / "transformers", max_shard_size="32KB")


def prepare_mlx(root):
    import mlx.core as mx
    from mlx_lm import convert

    mx.set_default_device(mx.cpu)
    root = Path(root)
    convert(str(root / "transformers"), mlx_path=str(root / "mlx"), quantize=True)


def inference(engine, path):
    prompt = "Once upon a time"
    if engine == "transformers":
        import torch
        import transformers
        from transformers import AutoModelForCausalLM, AutoTokenizer

        tokenizer = AutoTokenizer.from_pretrained(path, local_files_only=True)
        model = AutoModelForCausalLM.from_pretrained(path, local_files_only=True)
        batch = tokenizer(prompt, return_tensors="pt")
        with torch.inference_mode():
            output = model.generate(**batch, do_sample=False, max_new_tokens=5, min_new_tokens=5)
        count = int(output.shape[1] - batch["input_ids"].shape[1])
        version = transformers.__version__
    elif engine == "mlx":
        from importlib.metadata import version as package_version
        import mlx.core as mx
        from mlx_lm import load, stream_generate

        mx.set_default_device(mx.cpu)

        model, tokenizer = load(path)
        count = sum(1 for result in stream_generate(model, tokenizer, prompt, max_tokens=5) if result.token is not None)
        version = package_version("mlx-lm")
    elif engine == "vllm":
        from importlib.metadata import version as package_version
        from vllm import LLM, SamplingParams

        model = LLM(model=path, tokenizer=path, dtype="float32", enforce_eager=True, max_model_len=128)
        result = model.generate([prompt], SamplingParams(temperature=0, max_tokens=5, min_tokens=5))
        count = len(result[0].outputs[0].token_ids)
        version = package_version("vllm")
    else:
        raise ValueError(f"Unknown engine: {engine}")
    if count < 1:
        raise RuntimeError(f"{engine} produced zero tokens")
    print(json.dumps({"engine": engine, "version": version, "generated_tokens": count}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("engine", choices=["prepare", "prepare-mlx", "transformers", "mlx", "vllm"])
    parser.add_argument("path")
    args = parser.parse_args()
    if args.engine == "prepare":
        prepare(args.path)
    elif args.engine == "prepare-mlx":
        prepare_mlx(args.path)
    else:
        inference(args.engine, args.path)
