"""Create a tiny random Stable Diffusion pipeline for local worker QA.

No pretrained model files or recordings are fetched. Output is a structural
inference fixture, not a usable image generation model.
"""
import json
import pathlib
import sys

import torch
from diffusers import AutoencoderKL, DDIMScheduler, StableDiffusionPipeline, UNet2DConditionModel
from transformers import CLIPTextConfig, CLIPTextModel, CLIPTokenizer

torch.set_num_threads(1)
torch.manual_seed(42)
output = pathlib.Path(sys.argv[1])
output.mkdir(parents=True, exist_ok=True)
tokenizer_root = output.parent / "tokenizer-source"
tokenizer_root.mkdir(exist_ok=True)
tokens = list("abcdefghijklmnopqrstuvwxyz0123456789")
vocab = {token: i for i, token in enumerate(tokens + [t + "</w>" for t in tokens] + ["<|startoftext|>", "<|endoftext|>"])}
(tokenizer_root / "vocab.json").write_text(json.dumps(vocab))
(tokenizer_root / "merges.txt").write_text("#version: 0.2\n")
tokenizer = CLIPTokenizer(vocab=vocab, merges=[], model_max_length=77)
encoder = CLIPTextModel(CLIPTextConfig(vocab_size=len(vocab), hidden_size=32, intermediate_size=64, num_hidden_layers=1, num_attention_heads=4, max_position_embeddings=77, bos_token_id=vocab["<|startoftext|>"], eos_token_id=vocab["<|endoftext|>"], pad_token_id=vocab["<|endoftext|>"]))
unet = UNet2DConditionModel(sample_size=32, in_channels=4, out_channels=4, layers_per_block=1, block_out_channels=(32, 64), down_block_types=("CrossAttnDownBlock2D", "DownBlock2D"), up_block_types=("UpBlock2D", "CrossAttnUpBlock2D"), cross_attention_dim=32, attention_head_dim=4, norm_num_groups=8)
vae = AutoencoderKL(in_channels=3, out_channels=3, down_block_types=("DownEncoderBlock2D", "DownEncoderBlock2D"), up_block_types=("UpDecoderBlock2D", "UpDecoderBlock2D"), block_out_channels=(32, 64), layers_per_block=1, latent_channels=4, norm_num_groups=8, sample_size=64)
pipe = StableDiffusionPipeline(vae=vae, text_encoder=encoder, tokenizer=tokenizer, unet=unet, scheduler=DDIMScheduler(num_train_timesteps=20, clip_sample=False, steps_offset=1), safety_checker=None, feature_extractor=None, requires_safety_checker=False)
pipe.save_pretrained(output, safe_serialization=True)
print("Saved synthetic pipeline to", output)
