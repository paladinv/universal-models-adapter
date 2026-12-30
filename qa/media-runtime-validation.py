"""Real random-weight runtime validation; no pretrained weights are downloaded."""
import json,pathlib,subprocess,sys
import torch
from diffusers import (DiffusionPipeline,TextToVideoSDPipeline,UNet3DConditionModel,StableAudioPipeline,StableAudioDiTModel,AutoencoderOobleck,StableAudioProjectionModel,EDMDPMSolverMultistepScheduler)
from transformers import T5Config,T5EncoderModel
from peft import LoraConfig
root=pathlib.Path(sys.argv[1]).resolve(); root.mkdir(exist_ok=True,parents=True)
torch.set_num_threads(1);torch.manual_seed(7)
base=DiffusionPipeline.from_pretrained(str(root/'pipeline'),local_files_only=True)
video=TextToVideoSDPipeline(vae=base.vae,text_encoder=base.text_encoder,tokenizer=base.tokenizer,unet=UNet3DConditionModel(sample_size=8,block_out_channels=(32,64),down_block_types=('CrossAttnDownBlock3D','DownBlock3D'),up_block_types=('UpBlock3D','CrossAttnUpBlock3D'),layers_per_block=1,cross_attention_dim=32,attention_head_dim=4,norm_num_groups=8),scheduler=base.scheduler)
video.save_pretrained(root/'video-pipeline')
audio=StableAudioPipeline(vae=AutoencoderOobleck(encoder_hidden_size=8,downsampling_ratios=[2,2],channel_multiples=[1,2],decoder_channels=8,decoder_input_channels=4,audio_channels=2,sampling_rate=8000),text_encoder=T5EncoderModel(T5Config(vocab_size=base.text_encoder.config.vocab_size,d_model=32,d_ff=64,num_layers=1,num_heads=4,d_kv=8)),projection_model=StableAudioProjectionModel(text_encoder_dim=32,conditioning_dim=32,min_value=0,max_value=10),tokenizer=base.tokenizer,transformer=StableAudioDiTModel(sample_size=256,in_channels=4,out_channels=4,num_layers=1,attention_head_dim=16,num_attention_heads=2,num_key_value_attention_heads=1,cross_attention_dim=32,time_proj_dim=16,global_states_input_dim=64,cross_attention_input_dim=32),scheduler=EDMDPMSolverMultistepScheduler())
audio.save_pretrained(root/'audio-pipeline')
base.unet.add_adapter(LoraConfig(r=2,lora_alpha=2,target_modules=['to_q','to_k','to_v','to_out.0']))
for name,p in base.unet.named_parameters():
 if 'lora_' in name:p.data.normal_(0,0.01)
from peft import get_peft_model_state_dict
DiffusionPipelineClass=type(base)
DiffusionPipelineClass.save_lora_weights(root/'lora',unet_lora_layers=get_peft_model_state_dict(base.unet),safe_serialization=True)
worker=pathlib.Path('desktop/src-tauri/src/media/worker.py').resolve()
results={}
for modality in ['video','audio']:
 out=root/(modality+'-result');out.mkdir(exist_ok=True)
 request={'setup':{'modality':modality},'components':[{'role':'pipeline','model':{'root':str(root/(modality+'-pipeline')),'files':[]}}],'parameters':{'prompt':'synthetic runtime check','negative_prompt':'','width':64,'height':64,'frames':2,'seconds':0.1,'steps':2,'seed':0,'device':'cpu','batch':1},'output':str(out)}
 p=out/'request.json';p.write_text(json.dumps(request))
 result=subprocess.run([sys.executable,str(worker),str(p)],capture_output=True,text=True)
 (out/'runtime.log').write_text(result.stderr);(out/'result.json').write_text(result.stdout)
 assert result.returncode == 0,result.stderr
 results[modality]={'exit':result.returncode,'error':result.stderr[-2200:] if result.returncode else '', 'result':result.stdout}
print(json.dumps(results,indent=2))
# Exercise the production fusion recipe, then compare effective UNet outputs.
out=root/'fusion-result';out.mkdir(exist_ok=True)
lora_file=next((root/'lora').glob('*.safetensors'))
request={'family':'stable_diffusion','recipe':'merge_lora','components':[{'role':'pipeline','model':{'root':str(root/'pipeline'),'files':[]}},{'role':'lora','model':{'root':str(root/'lora'),'files':[{'path':lora_file.name}]}}],'output':str(out)}
p=root/'fusion-request.json';p.write_text(json.dumps(request))
result=subprocess.run([sys.executable,'desktop/src-tauri/src/media/derive.py',str(p)],capture_output=True,text=True)
(root/'fusion-runtime.log').write_text(result.stderr)
assert result.returncode==0,result.stderr
reference=DiffusionPipeline.from_pretrained(str(root/'pipeline'),local_files_only=True)
reference.load_lora_weights(str(root/'lora'),local_files_only=True)
fused=DiffusionPipeline.from_pretrained(str(out),local_files_only=True)
x=torch.randn(1,4,8,8); conditioning=torch.randn(1,5,32)
with torch.no_grad():
 a=reference.unet(x,1,encoder_hidden_states=conditioning).sample
 b=fused.unet(x,1,encoder_hidden_states=conditioning).sample
error=(a-b).abs().max().item()
assert error<1e-4,error
print(json.dumps({'fusion':'passed','max_absolute_error':error}))
# A nested weight name must survive the production worker's LoRA loader.
import shutil
nested=root/'nested-lora';(nested/'nested').mkdir(parents=True,exist_ok=True)
shutil.copyfile(lora_file,nested/'nested'/lora_file.name)
out=root/'nested-lora-result';out.mkdir(exist_ok=True)
request={'setup':{'modality':'image'},'components':[{'role':'pipeline','model':{'root':str(root/'pipeline'),'files':[]}},{'role':'lora','model':{'root':str(nested),'files':[{'path':'nested/'+lora_file.name}]}}],'parameters':{'prompt':'synthetic','width':64,'height':64,'steps':2,'seed':0,'device':'cpu','batch':1},'output':str(out)}
p=out/'request.json';p.write_text(json.dumps(request))
result=subprocess.run([sys.executable,str(worker),str(p)],capture_output=True,text=True)
(out/'runtime.log').write_text(result.stderr)
assert result.returncode==0,result.stderr
print(json.dumps({'nested_lora':'passed'}))
if not torch.cuda.is_available():
 request={'family':'flux','recipe':'int8','components':[{'role':'pipeline','model':{'root':str(root/'pipeline'),'files':[]}}],'output':str(root/'cuda-should-not-publish')}
 p=root/'cuda-request.json';p.write_text(json.dumps(request))
 result=subprocess.run([sys.executable,'desktop/src-tauri/src/media/derive.py',str(p)],capture_output=True,text=True)
 assert result.returncode!=0 and 'requires a complete FLUX pipeline and CUDA' in result.stderr,result.stderr
 print(json.dumps({'cuda':'unavailable; rejection guard passed, quantization not validated'}))
