"""Create tiny random local checkpoints for optional conversion integration checks.

Run with a workspace-local Python containing Transformers, PyTorch, PEFT,
SentencePiece and tokenizers. No model weights or tokenizers are downloaded.
"""
import argparse
import json
from pathlib import Path


def tokenizer(root):
    import sentencepiece as spm
    from transformers import LlamaTokenizer
    corpus = root / "corpus.txt"
    corpus.write_text(("hello world local model test adapter conversion inference one two three four five six seven eight nine ten abcdefghijklmnopqrstuvwxyz\n") * 200)
    spm.SentencePieceTrainer.train(input=str(corpus), model_prefix=str(root / "tiny"), vocab_size=60, hard_vocab_limit=False, model_type="unigram", user_defined_symbols=["<image>", "[IMG_BREAK]", "[IMG_END]"], bos_id=1, eos_id=2, unk_id=0, minloglevel=2)
    tok = LlamaTokenizer(vocab_file=str(root / "tiny.model"), legacy=True, extra_special_tokens={"image_token":"<image>", "boi_token":"[IMG_BREAK]", "eoi_token":"[IMG_END]"})
    tok.add_special_tokens({"additional_special_tokens": ["<image>", "[IMG_BREAK]", "[IMG_END]"]})
    return tok


def main():
    import torch
    from transformers import LlamaConfig, LlamaForCausalLM, SiglipVisionConfig, Gemma3TextConfig, Gemma3Config, Gemma3ForConditionalGeneration, SiglipImageProcessor
    from peft import LoraConfig, TaskType, get_peft_model
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--multimodal", action="store_true")
    args = parser.parse_args()
    root = args.destination.resolve()
    root.mkdir(parents=True, exist_ok=True)
    source = root / "source"
    if source.exists():
        raise ValueError("Choose a fresh fixture destination")
    source.mkdir()
    tok = tokenizer(root)
    tok.save_pretrained(source)
    config = LlamaConfig(vocab_size=64, hidden_size=64, intermediate_size=128, num_hidden_layers=1, num_attention_heads=2, num_key_value_heads=2, max_position_embeddings=512, bos_token_id=1, eos_token_id=2)
    if args.multimodal:
        vision = SiglipVisionConfig(hidden_size=64, intermediate_size=128, num_hidden_layers=2, num_attention_heads=2, image_size=32, patch_size=16)
        text = Gemma3TextConfig(vocab_size=64, hidden_size=64, intermediate_size=128, num_hidden_layers=1, num_attention_heads=2, num_key_value_heads=2, head_dim=32, max_position_embeddings=512, query_pre_attn_scalar=32, sliding_window=128, bos_token_id=1, eos_token_id=2)
        config = Gemma3Config(text_config=text.to_dict(), vision_config=vision.to_dict(), mm_tokens_per_image=4, image_token_index=tok.convert_tokens_to_ids("<image>"), boi_token_index=tok.convert_tokens_to_ids("[IMG_BREAK]"), eoi_token_index=tok.convert_tokens_to_ids("[IMG_END]"))
        model = Gemma3ForConditionalGeneration(config)
        processor = SiglipImageProcessor(size={"height":32,"width":32})
        processor.save_pretrained(source)
        preprocessor=json.loads((source/"preprocessor_config.json").read_text())
        preprocessor.update(image_seq_length=4,processor_class="Gemma3Processor")
        (source/"preprocessor_config.json").write_text(json.dumps(preprocessor))
        (source/"processor_config.json").write_text(json.dumps({"processor_class":"Gemma3Processor","image_seq_length":4}))
    else:
        model = LlamaForCausalLM(config)
    model.save_pretrained(source, safe_serialization=True)
    model.config._name_or_path = str(source)
    adapted = get_peft_model(model, LoraConfig(r=4, lora_alpha=8, target_modules=["q_proj", "v_proj"], task_type=TaskType.CAUSAL_LM))
    with torch.no_grad():
        for name, parameter in adapted.named_parameters():
            if "lora_B" in name:
                parameter.fill_(0.01)
    adapter = root / "adapter"
    adapted.save_pretrained(adapter, safe_serialization=True)
    config = json.loads((adapter / "adapter_config.json").read_text())
    config.update(base_model_name_or_path=str(source), revision="synthetic-original-v1")
    (adapter / "adapter_config.json").write_text(json.dumps(config))
    print(json.dumps({"source":str(source),"adapter":str(adapter),"multimodal":args.multimodal}))


if __name__ == "__main__":
    main()
