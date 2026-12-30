"""Validated media recipes keep source files intact and write independent variants."""
import json
import pathlib
import shutil
import sys


def main():
    import torch
    from diffusers import DiffusionPipeline

    data = json.loads(pathlib.Path(sys.argv[1]).read_text())
    components = data["components"]
    base = next(c["model"] for c in components if c["role"] in ("pipeline", "weights"))
    source = pathlib.Path(base["root"])
    output = pathlib.Path(data["output"])
    recipe = data["recipe"]
    dtype = torch.bfloat16 if recipe == "bf16" else torch.float16
    if recipe == "merge_lora":
        dtype = torch.float32
    if (source / "model_index.json").is_file():
        kwargs = {}
        if recipe in ("int8", "nf4"):
            if data["family"] != "flux" or not torch.cuda.is_available():
                raise ValueError("This quantization recipe requires a complete FLUX pipeline and CUDA")
            import bitsandbytes  # Explicitly installed by the user in a compatible CUDA environment.
            from diffusers.quantizers import PipelineQuantizationConfig
            quant_kwargs = {"load_in_8bit": True} if recipe == "int8" else {"load_in_4bit": True, "bnb_4bit_quant_type": "nf4", "bnb_4bit_compute_dtype": dtype}
            kwargs["quantization_config"] = PipelineQuantizationConfig(quant_backend="bitsandbytes_8bit" if recipe == "int8" else "bitsandbytes_4bit", quant_kwargs=quant_kwargs, components_to_quantize=["transformer"])
            kwargs["device_map"] = "balanced"
        pipe = DiffusionPipeline.from_pretrained(str(source), local_files_only=True, torch_dtype=dtype, **kwargs)
        if recipe == "merge_lora":
            loras = [c["model"] for c in components if c["role"] == "lora"]
            if not loras:
                raise ValueError("Add a compatible LoRA to the setup first")
            for index, model in enumerate(loras):
                weights = [f["path"] for f in model["files"] if f["path"].endswith(".safetensors")]
                if len(weights) != 1:
                    raise ValueError("Merge requires standalone SafeTensors LoRAs")
                pipe.load_lora_weights(model["root"], weight_name=weights[0], adapter_name="uma_%d" % index, local_files_only=True)
            pipe.set_adapters(["uma_%d" % i for i in range(len(loras))])
            pipe.fuse_lora(safe_fusing=True)
            pipe.unload_lora_weights()
        pipe.save_pretrained(str(output), safe_serialization=True)
        # Reload the independent files before publication. Actual generation is still required.
        del pipe
        if torch.cuda.is_available():
            torch.cuda.empty_cache()
        DiffusionPipeline.from_pretrained(str(output), local_files_only=True, torch_dtype=dtype)
    elif recipe in ("fp16", "bf16"):
        from safetensors import safe_open
        from safetensors.torch import save_file
        for file in base["files"]:
            path = pathlib.Path(file["path"])
            target = output / path
            target.parent.mkdir(parents=True, exist_ok=True)
            if path.suffix == ".safetensors":
                with safe_open(str(source / path), framework="pt", device="cpu") as weights:
                    tensors = {key: weights.get_tensor(key).to(dtype=dtype) if weights.get_tensor(key).is_floating_point() else weights.get_tensor(key) for key in weights.keys()}
                    save_file(tensors, str(target), metadata=weights.metadata())
                with safe_open(str(target), framework="pt", device="cpu") as checked:
                    if not list(checked.keys()):
                        raise ValueError("Converted asset has no tensors")
            else:
                shutil.copyfile(source / path, target)
    else:
        raise ValueError("LoRA merge requires a complete supported Diffusers pipeline")
    print(json.dumps({"recipe": recipe, "torch_version": torch.__version__, "validation": "reloaded output; generation still required"}))


if __name__ == "__main__":
    main()
