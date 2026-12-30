"""Offline local Diffusers generation. Runs only in a user-selected environment."""
import json
import pathlib
import sys
import time


def main():
    import torch
    import diffusers
    from diffusers import DiffusionPipeline

    data = json.loads(pathlib.Path(sys.argv[1]).read_text())
    params, setup = data["parameters"], data["setup"]
    if setup["modality"] != "image" and params.get("batch", 1) > 1:
        raise ValueError("This video/audio connector exports one sample per job; choose batch 1")
    components = data["components"]
    base = next(c["model"] for c in components if c["role"] in ("pipeline", "weights"))
    root = pathlib.Path(base["root"])
    if not (root / "model_index.json").exists():
        raise ValueError("Diffusers connector requires a complete local pipeline; use native app import for single-file checkpoints")
    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    requested = params.get("device", "auto")
    if requested and requested != "auto":
        if requested == "cuda" and not torch.cuda.is_available():
            raise ValueError("CUDA acceleration is not available in this environment")
        if requested == "mps" and not torch.backends.mps.is_available():
            raise ValueError("MPS acceleration is not available in this environment")
        device = requested
    dtype = torch.float16 if device == "cuda" else torch.float32
    started = time.perf_counter()
    pipe = DiffusionPipeline.from_pretrained(str(root), torch_dtype=dtype, local_files_only=True)
    for item in components:
        model, role = item["model"], item["role"]
        if role in ("pipeline", "weights"):
            continue
        path = pathlib.Path(model["root"])
        weights = [path / f["path"] for f in model["files"] if f["path"].endswith(".safetensors")]
        if role == "lora" and len(weights) == 1:
            pipe.load_lora_weights(str(path), weight_name=str(weights[0].relative_to(path)), local_files_only=True)
        else:
            raise ValueError("Separate %s components require an explicit application workflow" % role)
    if params.get("offload") and device == "cuda":
        pipe.enable_model_cpu_offload()
    else:
        pipe.to(device)
    if params.get("tiled") and hasattr(pipe, "enable_vae_tiling"):
        pipe.enable_vae_tiling()
    load_ms = (time.perf_counter() - started) * 1000
    if device == "cuda":
        torch.cuda.reset_peak_memory_stats()
    kwargs = dict(prompt=params["prompt"], num_inference_steps=params["steps"], generator=torch.Generator(device="cpu").manual_seed(params["seed"]))
    if setup["modality"] == "audio":
        kwargs["audio_end_in_s"] = params["seconds"]
    else:
        kwargs.update(width=params["width"], height=params["height"])
        if setup["modality"] == "video":
            kwargs["num_frames"] = params["frames"]
        else:
            kwargs["num_images_per_prompt"] = max(1, params.get("batch", 1))
    if params.get("negative_prompt"):
        kwargs["negative_prompt"] = params["negative_prompt"]
    started = time.perf_counter()
    result = pipe(**kwargs)
    elapsed = time.perf_counter() - started
    output = pathlib.Path(data["output"])
    names = []
    measured_units = 0
    if hasattr(result, "images"):
        for i, image in enumerate(result.images):
            name = "image-%d.png" % i
            image.save(output / name)
            names.append(name)
        measured_units = len(names)
    elif hasattr(result, "frames"):
        from diffusers.utils import export_to_video
        frames = result.frames[0]
        export_to_video(frames, str(output / "video.mp4"), fps=max(1, round(params["frames"] / params["seconds"])))
        names.append("video.mp4")
        measured_units = len(frames)
    elif hasattr(result, "audios"):
        import soundfile
        audio = result.audios[0].float().cpu().numpy() if hasattr(result.audios[0], "cpu") else result.audios[0]
        soundfile.write(output / "audio.wav", audio.T, pipe.vae.sampling_rate)
        names.append("audio.wav")
        measured_units = audio.shape[-1] / pipe.vae.sampling_rate
    else:
        raise ValueError("This pipeline returned an unsupported output type")
    try:
        import resource
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        rss = rss if sys.platform == "darwin" else rss * 1024
    except ImportError:
        rss = None
    print(json.dumps({"outputs": names, "metrics": {"load_ms": load_ms, "generation_ms": elapsed * 1000, "units_per_second": measured_units / elapsed, "unit": {"video": "frames", "audio": "audio seconds", "image": "images"}[setup["modality"]], "peak_rss_bytes": rss, "peak_gpu_bytes": torch.cuda.max_memory_allocated() if device == "cuda" else None, "runtime_version": diffusers.__version__, "device": device}}))


if __name__ == "__main__":
    main()
