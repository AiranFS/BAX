"""把普通标牌和遮挡标牌网络并到一个共享 RGB 输入的推理图。"""
import argparse
import hashlib
from pathlib import Path

import numpy as np
import onnx
from onnx.reference import ReferenceEvaluator


def merge(primary, hud, out):
    base, occluded = (onnx.load(str(p)) for p in (primary, hud))
    assert base.opset_import == occluded.opset_import and base.ir_version == occluded.ir_version
    for model in (base, occluded):
        onnx.checker.check_model(model, full_check=True)
        assert [i.name for i in model.graph.input] == ['rgb']
        assert [o.name for o in model.graph.output] == ['logits']
    samples = np.random.default_rng(8513).random((3, 3, 48, 48), dtype=np.float32)
    expected = [ReferenceEvaluator(model).run(None, {'rgb':samples})[0] for model in (base, occluded)]
    extra = onnx.compose.add_prefix(occluded, 'hud_').graph
    for node in extra.node:
        for i, name in enumerate(node.input):
            if name == 'hud_rgb':
                node.input[i] = 'rgb'
    base.graph.node.extend(extra.node)
    base.graph.initializer.extend(extra.initializer)
    base.graph.output.extend(extra.output)
    onnx.checker.check_model(base, full_check=True)
    assert [o.name for o in base.graph.output] == ['logits', 'hud_logits']
    for ref, got in zip(expected, ReferenceEvaluator(base).run(None, {'rgb':samples}), strict=True):
        np.testing.assert_allclose(got, ref, atol=1e-6, rtol=1e-6)
    data = base.SerializeToString()
    assert len(data) < 500000
    out.parent.mkdir(exist_ok=True, parents=True)
    out.write_bytes(data)
    print(len(data), hashlib.sha256(data).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    for arg in ('primary', 'hud', 'out'):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    merge(args.primary, args.hud, args.out)
