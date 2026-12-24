"""固定轮数训练。独立合成验证集只在训练完成后使用。"""
import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
import onnx
from onnx.reference import ReferenceEvaluator
import torch
from torch import nn

from synth import GROUPS, ROOT, LOCAL, dataset, split_icons


def model():
    layers = []
    width = 3
    for out in (16, 24, 40, 64):
        layers.extend([nn.Conv2d(width, out, 3, stride=2, padding=1, bias=False),
                       nn.BatchNorm2d(out), nn.ReLU()])
        width = out
    return nn.Sequential(*layers, nn.Flatten(), nn.Linear(64*3*3, 3))


def batches(x):
    return torch.from_numpy(x).to('cuda', dtype=torch.float32).div_(255)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', type=Path, default=LOCAL / 'lastseen.onnx')
    ap.add_argument('--metrics', type=Path, default=LOCAL / 'metrics.json')
    ap.add_argument('--no-deploy', action='store_true')
    args = ap.parse_args()
    torch.manual_seed(8513)
    torch.backends.cudnn.deterministic = True
    torch.backends.cudnn.allow_tf32 = False
    gpu = torch.cuda.get_device_name()
    print(gpu, torch.__version__)
    train, test = split_icons()
    x, y, _ = dataset(train, False)
    print('train', x.shape, len(train))
    x = batches(x)
    y = torch.from_numpy(y).cuda()
    net = model().cuda().train()
    opt = torch.optim.AdamW(net.parameters(), lr=.003)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=12)
    for epoch in range(12):
        total = torch.zeros((), device='cuda')
        for idx in torch.randperm(len(y), device='cuda').split(256):
            opt.zero_grad(set_to_none=True)
            loss = nn.functional.cross_entropy(net(x[idx]), y[idx])
            loss.backward()
            opt.step()
            total += loss.detach()*len(idx)
        schedule.step()
        print('epoch',epoch+1,'loss',float(total)/len(y))
    torch.save(net.state_dict(), LOCAL / 'lastseen.pt')
    net.eval()
    vx, vy, groups = dataset(test, True)
    with torch.inference_mode():
        output = torch.cat([net(batch) for batch in batches(vx).split(256)]).cpu().numpy()
    assert np.isfinite(output).all()
    pred = output.argmax(1)
    counts = {name: np.bincount(pred[groups==g], minlength=3).tolist()
              for g,name in enumerate(GROUPS)}
    print('validation',len(test),counts)
    report = dict(gpu=gpu, torch=str(torch.__version__), icons=[len(train),len(test)],
                  n_train=len(y), n_valid=len(vy), accuracy=float((pred==vy).mean()),
                  predictions=counts, classes=['enemy','friendly','background'])
    net.cpu()
    path = args.out
    path.parent.mkdir(parents=True, exist_ok=True)
    indices = np.concatenate((np.arange(0,5040,240), np.arange(5120,len(vy),80)))
    example = torch.from_numpy(vx[indices]).float()/255
    torch.onnx.export(net, example[:2], str(path), opset_version=17, dynamo=False,
                      input_names=['rgb'], output_names=['logits'],
                      dynamic_axes={'rgb':{0:'N'}, 'logits':{0:'N'}})
    data = path.read_bytes()
    assert len(data) < 500000
    graph = onnx.load(str(path))
    onnx.checker.check_model(graph, full_check=True)
    ref = ReferenceEvaluator(graph)
    errors = {}
    for n in (1, 3, len(example)):
        logits, = ref.run(None, {'rgb':example[:n].numpy()})
        assert logits.shape == (n,3) and logits.dtype == np.float32
        expected = output[indices][:n]
        np.testing.assert_allclose(logits,expected,rtol=1e-4,atol=1e-4)
        errors[n] = float(np.abs(logits-expected).max())
    report.update(bytes=len(data),sha256=hashlib.sha256(data).hexdigest(),max_error=errors)
    args.metrics.write_text(json.dumps(report,indent=2),encoding='utf8')
    if not args.no_deploy:
        target = ROOT / 'extensions/lastseen/models/lastseen.onnx'
        target.parent.mkdir(parents=True,exist_ok=True)
        target.write_bytes(data)
    print('export',len(data),errors,report['accuracy'],report['sha256'])


if __name__ == '__main__':
    main()
