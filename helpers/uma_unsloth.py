"""Optional cooperative checkpoint capture for UMA. No network or background uploads.

Install alongside a user-controlled Unsloth/Transformers training script:

    trainer.add_callback(make_callback(
        workspace='/path/selected/in/UMA', run_id='my-run',
        base_model={'reference': 'owner/model', 'revision': 'exact-commit'},
        run_context={'exported_run': exported_run_configuration},
    ))

The callback waits at on_save, after a single-process Trainer finishes its save.
Do not call publish_completed from a filesystem watcher or mid-save. Studio has
no stable callback-install API; use guided verified saves when you cannot add it
to your training script. Distributed trainers need a dedicated integration.
"""
from __future__ import annotations

import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import stat
import time
import uuid

PROTOCOL = 1


def _version(package):
    try:
        return importlib.metadata.version(package)
    except importlib.metadata.PackageNotFoundError:
        return 'unknown'


def _json_new(path, value):
    with path.open('x', encoding='utf-8') as output:
        json.dump(value, output, ensure_ascii=False, sort_keys=True)
        output.flush()
        os.fsync(output.fileno())


def _inventory(root):
    files = []
    for directory, dirs, names in os.walk(root, followlinks=False):
        for name in dirs + names:
            path = Path(directory) / name
            mode = path.lstat().st_mode
            if not (stat.S_ISREG(mode) or stat.S_ISDIR(mode)):
                raise ValueError(f'Export ordinary files first; unsupported checkpoint entry: {path}')
        for name in names:
            path = Path(directory) / name
            before = path.stat()
            digest = hashlib.sha256()
            with path.open('rb') as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b''):
                    digest.update(chunk)
            after = path.stat()
            if (before.st_ino, before.st_size, before.st_mtime_ns) != (after.st_ino, after.st_size, after.st_mtime_ns):
                raise RuntimeError('Checkpoint changed after completed-save boundary')
            files.append({'path': path.relative_to(root).as_posix(), 'bytes': after.st_size, 'hash': digest.hexdigest()})
    # Match Rust Path's component ordering, including files beside subdirectories.
    files.sort(key=lambda entry: tuple(Path(entry['path']).parts))
    return files


def publish_completed(checkpoint, *, workspace, run_id, base_model, run_context,
                      runtime=None, timeout=3600, poll_seconds=0.5):
    """Hold a completed save until UMA acknowledges it. Caller must own the writer.

    All writers and checkpoint rotation must stay behind this call. On timeout
    the request is withdrawn before control returns. UMA refuses to publish
    within the last 10 seconds of the deadline. Originals are never removed.
    Returns captured/skipped/failed/timeout; failure does not imply a snapshot.
    """
    workspace = Path(workspace).expanduser().resolve(strict=True)
    original = Path(checkpoint).expanduser()
    checkpoint = original.resolve(strict=True)
    if original.is_symlink() or not checkpoint.is_dir():
        raise ValueError('Use an ordinary checkpoint directory')
    relative = checkpoint.relative_to(workspace)
    if not relative.parts:
        raise ValueError('Select the parent workspace, not the checkpoint itself')
    if not run_id or not base_model.get('reference') or not run_context:
        raise ValueError('Run identity, base model and run configuration/provenance are required')
    if timeout < 30:
        raise ValueError('Capture timeout must allow at least 30 seconds')
    trainer_state = json.loads((checkpoint / 'trainer_state.json').read_text(encoding='utf-8'))
    if not isinstance(trainer_state.get('global_step'), int) or trainer_state['global_step'] < 0:
        raise ValueError('Checkpoint has no valid training step')
    inbox = workspace / '.uma-capture'
    inbox.mkdir(exist_ok=True, mode=0o700)
    if inbox.is_symlink():
        raise ValueError('Helper inbox must be a real directory')
    request_id = str(uuid.uuid4())
    request = inbox / f'{request_id}.ready.json'
    ack = inbox / f'{request_id}.ack.json'
    deadline = int(time.time() * 1000) + int(timeout * 1000)
    manifest = {
        'schema_version': PROTOCOL, 'request_id': request_id,
        'checkpoint': relative.as_posix(), 'run_id': run_id,
        'kind': 'training_checkpoint', 'step': trainer_state['global_step'],
        'runtime': runtime or {'backend': 'custom', 'unsloth': _version('unsloth')},
        'base_model': base_model, 'run_context': run_context,
        'files': _inventory(checkpoint), 'deadline_ms': deadline,
    }
    stage = inbox / f'.{request_id}.tmp'
    _json_new(stage, manifest)
    stage.rename(request)
    try:
        while int(time.time() * 1000) < deadline:
            if ack.exists():
                if ack.is_symlink():
                    raise ValueError('Invalid acknowledgement link')
                receipt = json.loads(ack.read_text(encoding='utf-8'))
                if receipt.get('request_id') != request_id or receipt.get('status') not in ('captured', 'skipped', 'failed'):
                    raise ValueError('Invalid capture acknowledgement')
                return receipt
            time.sleep(poll_seconds)
        return {'request_id': request_id, 'status': 'timeout', 'message': 'No capture receipt; use a verified save'}
    finally:
        request.unlink(missing_ok=True)
        ack.unlink(missing_ok=True)


def make_callback(*, workspace, run_id, base_model, run_context, timeout=3600):
    """Create a Transformers TrainerCallback without patching Unsloth internals.

    Supports single-process Trainer on_save boundaries. No distributed, async
    background-save or model-only save contract is claimed.
    """
    from transformers import TrainerCallback

    class UmaCaptureCallback(TrainerCallback):
        def on_train_begin(self, args, state, control, **kwargs):
            if int(getattr(args, 'world_size', 1)) != 1:
                raise ValueError('UMA helper requires a single-process trainer')
            if getattr(args, 'save_only_model', False):
                raise ValueError('UMA resume capture requires full training state')

        def on_save(self, args, state, control, **kwargs):
            if int(getattr(args, 'world_size', 1)) != 1 or not state.is_world_process_zero:
                return control
            output = Path(args.output_dir)
            checkpoint = output / f'checkpoint-{state.global_step}'
            config = args.to_dict() if hasattr(args, 'to_dict') else {}
            config = {key: value for key, value in config.items()
                      if not any(secret in key.lower() for secret in ('hub_token', 'access_token', 'hf_token', 'password', 'secret', 'credential'))}
            context = dict(run_context)
            context['training_arguments'] = config
            context['original_output_dir'] = str(output.resolve())
            receipt = publish_completed(
                checkpoint, workspace=workspace, run_id=run_id,
                base_model=base_model, run_context=context,
                runtime={'backend': 'transformers', 'transformers': _version('transformers'),
                         'unsloth': _version('unsloth'), 'torch': _version('torch')},
                timeout=timeout,
            )
            # Surface failure without claiming the latest checkpoint was archived.
            if receipt['status'] in ('failed', 'timeout'):
                import warnings
                warnings.warn(f"UMA checkpoint capture {receipt['status']}: {receipt.get('message', '')}")
            return control

    return UmaCaptureCallback()
