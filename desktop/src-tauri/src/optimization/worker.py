"""UMA local conversion worker. Runs only for an explicitly selected plan action.

No model code is trusted or fetched. Dependencies can be fetched only by the
separate managed setup operation. Every model input is copied and hash checked.
"""
import gc
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import signal
import threading
import time


def call(args, **kwargs):
    print("Running:", " ".join(map(str, args)), flush=True)
    subprocess.run(list(map(str, args)), check=True, stdin=subprocess.DEVNULL, **kwargs)


def regular(path):
    path = Path(path)
    if path.is_symlink():
        raise ValueError(f"Refusing symbolic link: {path}")
    return path


def write_json(path, data):
    path = regular(path)
    temporary = regular(path.with_suffix(".tmp"))
    temporary.write_text(json.dumps(data, indent=2), encoding="utf-8")
    temporary.replace(path)


def digest(path):
    value = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def snapshot(source, files, target):
    source = Path(source).resolve(strict=True)
    if target.exists():
        regular(target)
        shutil.rmtree(target)
    target.mkdir()
    for item in files:
        relative = Path(item["path"])
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError("Unsafe snapshot member")
        path = (source / relative).resolve(strict=True)
        # HF snapshots can reference a sibling blob; Rust validated the recorded boundary.
        out = target / relative
        out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, out)
        if out.stat().st_size != item["bytes"] or digest(out) != item["hash"]:
            raise ValueError(f"Input changed during staging: {relative}")
    return target


def setup(request):
    directory = regular(request["directory"])
    profile = request["profile"]
    ready = regular(directory / "ready.json")
    if ready.exists():
        print("Managed environment is already installed.", flush=True)
        return
    venv = regular(directory / "venv")
    if not venv.exists():
        call([sys.executable, "-m", "venv", venv])
    python = venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    env = dict(os.environ, PIP_CONFIG_FILE=os.devnull, PIP_DISABLE_PIP_VERSION_CHECK="1")
    pip = [python, "-m", "pip", "install", "--index-url", "https://pypi.org/simple"]
    if profile == "gguf":
        source = regular(directory / "llama.cpp")
        if not source.exists():
            source.mkdir()
            call(["git", "init", source])
            call(["git", "-C", source, "remote", "add", "origin", "https://github.com/ggml-org/llama.cpp.git"])
        call(["git", "-C", source, "fetch", "--depth", "1", "origin", request["llama_commit"]])
        call(["git", "-C", source, "checkout", "--detach", request["llama_commit"]])
        actual = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
        if actual != request["llama_commit"]:
            raise ValueError("Converter checkout did not match the recipe")
        call(pip + ["-r", source / "requirements.txt"], env=env)
        cmake = shutil.which("cmake")
        if not cmake:
            call(pip + ["cmake==3.31.6"], env=env)
            cmake = venv / ("Scripts/cmake.exe" if os.name == "nt" else "bin/cmake")
        call([cmake, "-S", source, "-B", source / "build", "-DGGML_NATIVE=OFF", "-DLLAMA_CURL=OFF", "-DLLAMA_BUILD_TESTS=OFF"])
        call([cmake, "--build", source / "build", "--config", "Release", "--target", "llama-quantize", "-j", "2"])
    elif profile == "merge":
        call(pip + ["torch==2.16.0", "transformers==4.57.6", "peft==0.17.1", "safetensors==0.8.0", "accelerate==1.16.0", "pillow==13.0.0"], env=env)
    elif profile in ("mlx", "mlx_vlm"):
        if sys.platform != "darwin" or os.uname().machine != "arm64":
            raise ValueError("Managed MLX setup requires Apple Silicon")
        package = "mlx-lm==0.32.2" if profile == "mlx" else "mlx-vlm==0.8.6"
        call(pip + [package], env=env)
    else:
        raise ValueError("Unknown setup profile")
    # The environment is immutable after setup; exact transitive versions are recorded.
    frozen = subprocess.check_output([str(python), "-m", "pip", "freeze"], text=True)
    write_json(ready, {"profile": profile, "recipe_version": 1, "llama_commit": request["llama_commit"] if profile == "gguf" else None, "packages": frozen})
    print("Managed tools are ready. App environments were not changed.", flush=True)


def hf_class(config, multimodal):
    import transformers
    if multimodal:
        if config.get("vision_config") or "vl" in config.get("model_type", "") or "llava" in config.get("model_type", ""):
            name = "AutoModelForImageTextToText"
        else:
            name = "AutoModelForAudioTextToText"
        if not hasattr(transformers, name):
            raise ValueError(f"This installed Transformers version has no {name} recipe")
        return getattr(transformers, name)
    return transformers.AutoModelForCausalLM


def merge(request, source, output, work):
    import torch
    from peft import PeftModel
    adapter = request.get("adapter")
    if not adapter or not request.get("base_provenance", "").strip():
        raise ValueError("The original base snapshot and provenance are required")
    adapter_path = snapshot(adapter["root"], adapter["files"], work / "adapter-input")
    config = json.loads((source / "config.json").read_text())
    cls = hf_class(config, request["multimodal"])
    base = cls.from_pretrained(str(source), local_files_only=True, trust_remote_code=False, torch_dtype="auto", device_map="cpu")
    model = PeftModel.from_pretrained(base, str(adapter_path), local_files_only=True)
    merged = model.merge_and_unload(safe_merge=True)
    merged.save_pretrained(output, safe_serialization=True)
    # Preserve matching preprocessing and tokenizer assets without touching training state.
    for directory in (source, adapter_path):
        for path in directory.rglob("*"):
            if path.is_file() and path.suffix in (".json", ".model", ".txt", ".jinja", ".tiktoken", ".vocab") and path.name not in ("adapter_config.json", "trainer_state.json", "training_args.json"):
                destination = output / path.relative_to(directory)
                if path.name == "config.json":
                    continue
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, destination)
    del merged, model, base
    gc.collect()
    checked = cls.from_pretrained(str(output), local_files_only=True, trust_remote_code=False, torch_dtype="auto", device_map="cpu")
    del checked
    gc.collect()
    return {"reload": True, "merge": "safe_merge", "base_provenance": request["base_provenance"]}


def converter_command(converter, *arguments):
    # Isolate Python from ambient paths while allowing the converter's own
    # checked-out conversion/ and gguf-py/ modules beside its entry point.
    wrapper = "import runpy,sys; from pathlib import Path; p=sys.argv.pop(1); sys.argv[0]=p; sys.path.insert(0,str(Path(p).resolve().parent)); runpy.run_path(p,run_name='__main__')"
    return [sys.executable, "-I", "-c", wrapper, converter, *arguments]


def convert(request, source, output, work):
    recipe = request["recipe"]
    if recipe.startswith("mlx_"):
        import mlx.core as mx
        # Conversion is an offline CPU operation; inference can use the user's GPU.
        mx.set_default_device(mx.cpu)
        module = "mlx_vlm.convert" if request["multimodal"] else "mlx_lm.convert"
        if request["multimodal"]:
            from mlx_vlm.convert import convert as convert_model
        else:
            from mlx_lm.convert import convert as convert_model
        output.rmdir()
        convert_model(hf_path=str(source), mlx_path=str(output), quantize=True, q_bits=int(recipe.split("_")[1]), trust_remote_code=False)
        if request["multimodal"]:
            from mlx_vlm import load
        else:
            from mlx_lm import load
        if request["multimodal"]:
            checked = load(str(output), lazy=True, trust_remote_code=False)
        else:
            checked = load(str(output), lazy=True, tokenizer_config={"trust_remote_code": False})
        del checked
        return {"reload": True, "module": module}
    quant = {"gguf_q4_k_m": "Q4_K_M", "gguf_q5_k_m": "Q5_K_M", "gguf_q8_0": "Q8_0", "gguf_f16": None}.get(recipe)
    if recipe not in ("gguf_q4_k_m", "gguf_q5_k_m", "gguf_q8_0", "gguf_f16"):
        raise ValueError("Unsupported conversion recipe")
    weights = [source / f["path"] for f in request["source_files"] if f["path"].endswith(".gguf") or Path(f["path"]).name.startswith("sha256-")]
    full = work / "converted-f16.gguf"
    projector = None
    if weights:
        language = [w for w in weights if "mmproj" not in w.name.lower()]
        if len(language) != 1:
            raise ValueError("This recipe requires one standalone floating-point GGUF; use the complete SafeTensors source for split weights")
        full = language[0]
        for companion in weights:
            if "mmproj" in companion.name.lower():
                projector = output / "mmproj-f16.gguf"
                shutil.copyfile(companion, projector)
    else:
        converter = request.get("converter")
        if not converter or not Path(converter).is_file():
            raise ValueError("Select convert_hf_to_gguf.py or enable isolated GGUF setup")
        call(converter_command(converter, source, "--outfile", full, "--outtype", "f16"))
        if request["multimodal"]:
            projector = output / "mmproj-f16.gguf"
            call(converter_command(converter, source, "--mmproj", "--outfile", projector, "--outtype", "f16"))
    result = output / ("model-" + (quant or "f16") + ".gguf")
    if quant:
        quantizer = request.get("quantizer")
        if not quantizer or not Path(quantizer).is_file():
            raise ValueError("Select llama-quantize or enable isolated GGUF setup")
        call([quantizer, full, result, quant])
    else:
        shutil.copyfile(full, result)
    if full.parent == work:
        full.unlink()
    # mmap-based format reload, independent of target-app inference checks.
    try:
        from gguf import GGUFReader
    except ImportError as error:
        raise ValueError("The selected Python needs the llama.cpp gguf package; enable GGUF setup") from error
    for path in [result] + ([projector] if projector else []):
        GGUFReader(str(path))
    return {"reload": True, "components": {result.name: "language", **({projector.name: "projector_and_encoders"} if projector else {})}}


def main(request):
    if request["operation"] == "setup":
        setup(request)
        return
    for name in ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE", "HF_DATASETS_OFFLINE"):
        os.environ[name] = "1"
    output = regular(request["output"])
    work = output.parent
    if output.exists():
        # Interrupted unpublished outputs are owned by this action and can be rebuilt.
        shutil.rmtree(output)
    output.mkdir()
    source = snapshot(request["source"], request["source_files"], work / "source-input")
    if request["operation"] == "merge":
        result = merge(request, source, output, work)
    else:
        result = convert(request, source, output, work)
    packages = {}
    for package in ("torch", "transformers", "peft", "mlx-lm", "mlx-vlm", "gguf"):
        try:
            packages[package] = importlib.metadata.version(package)
        except importlib.metadata.PackageNotFoundError:
            pass
    result.update(recipe=request["recipe"], source_id=request["source_id"], packages=packages, inference="Requires an explicit target-app check", quality="Not assessed")
    result["files"] = [{"path": str(path.relative_to(output)), "sha256": digest(path), "bytes": path.stat().st_size} for path in output.rglob("*") if path.is_file()]
    write_json(work / "provenance.json", result)
    print("Output structurally reloaded. Verify inference and modalities before cleanup.", flush=True)


if __name__ == "__main__":
    # A parent crash must not leave an orphan converter racing a resumed action.
    parent = os.getppid()
    def watch_parent():
        while True:
            time.sleep(1)
            if os.getppid() != parent:
                if os.name == "nt":
                    subprocess.run(["taskkill", "/PID", str(os.getpid()), "/T", "/F"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                else:
                    os.killpg(os.getpgrp(), signal.SIGKILL)
                os._exit(1)
    threading.Thread(target=watch_parent, daemon=True).start()
    try:
        main(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")))
    except Exception as error:
        print(f"Conversion stopped: {type(error).__name__}: {error}", file=sys.stderr, flush=True)
        raise SystemExit(1)
