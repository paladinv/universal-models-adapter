"""Offline tiny GPT-2 training roundtrip. No downloads and no Unsloth UI claim.

Used by the ignored Rust integration test with UMA_TRAINING_PYTHON pointing at
an existing environment containing PyTorch, Transformers, and safetensors.
"""
import hashlib
import json
from pathlib import Path
import sys

import torch
from transformers import GPT2Config, GPT2LMHeadModel
import transformers

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'helpers'))
from uma_unsloth import publish_completed

torch.set_num_threads(1)
torch.manual_seed(123)


def digest(model):
    value = hashlib.sha256()
    for name, tensor in sorted(model.state_dict().items()):
        value.update(name.encode())
        value.update(tensor.detach().cpu().contiguous().numpy().tobytes())
    return value.hexdigest()


def step(model, optimizer, scheduler):
    model.train()
    optimizer.zero_grad()
    tokens = torch.randint(0, 32, (2, 8))
    loss = model(input_ids=tokens, labels=tokens).loss
    loss.backward()
    optimizer.step()
    scheduler.step()
    return float(loss.detach())


mode, folder = sys.argv[1:3]
folder = Path(folder)
if mode == 'capture':
    model = GPT2LMHeadModel(GPT2Config(vocab_size=32, n_positions=16, n_embd=16, n_layer=1, n_head=2))
    base_hash = digest(model)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.001)
    scheduler = torch.optim.lr_scheduler.StepLR(optimizer, step_size=1, gamma=0.9)
    step(model, optimizer, scheduler)
    checkpoint = folder / 'outputs' / 'tiny-gpt2' / 'checkpoint-1'
    checkpoint.mkdir(parents=True)
    model.save_pretrained(checkpoint, safe_serialization=True)
    torch.save(optimizer.state_dict(), checkpoint / 'optimizer.pt')
    torch.save(scheduler.state_dict(), checkpoint / 'scheduler.pt')
    torch.save(torch.get_rng_state(), checkpoint / 'rng_state.pth')
    (checkpoint / 'trainer_state.json').write_text(json.dumps({'global_step': 1, 'max_steps': 3}))
    receipt = publish_completed(
        checkpoint, workspace=folder, run_id='tiny-gpt2',
        base_model={'reference': 'fixture/tiny-gpt2', 'content_hash': base_hash},
        runtime={'backend': 'pytorch-custom-loop', 'torch': torch.__version__, 'transformers': transformers.__version__},
        run_context={'model_config': model.config.to_dict(), 'optimizer': 'AdamW', 'lr': 0.001,
                     'scheduler': {'type': 'StepLR', 'step_size': 1, 'gamma': 0.9}, 'seed': 123,
                     'original_run': {'id': 'tiny-gpt2', 'output_dir': str(checkpoint.parent)}},
        timeout=120, poll_seconds=0.05,
    )
    if receipt['status'] != 'captured':
        raise RuntimeError(receipt)
    loss = step(model, optimizer, scheduler)
    (folder / 'expected.json').write_text(json.dumps({'step': 2, 'loss': loss, 'weights': digest(model)}))
elif mode == 'resume':
    model = GPT2LMHeadModel.from_pretrained(folder, local_files_only=True)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.001)
    scheduler = torch.optim.lr_scheduler.StepLR(optimizer, step_size=1, gamma=0.9)
    optimizer.load_state_dict(torch.load(folder / 'optimizer.pt', weights_only=True, map_location='cpu'))
    scheduler.load_state_dict(torch.load(folder / 'scheduler.pt', weights_only=True, map_location='cpu'))
    torch.set_rng_state(torch.load(folder / 'rng_state.pth', weights_only=True, map_location='cpu'))
    loss = step(model, optimizer, scheduler)
    (folder.parent / 'resumed.json').write_text(json.dumps({'step': 2, 'loss': loss, 'weights': digest(model)}))
else:
    raise ValueError(mode)
