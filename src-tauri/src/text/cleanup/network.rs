//! The ONNX model, run on the CPU by `tract`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use tract_linalg::multithread::{multithread_tract_scope, Executor};
use tract_onnx::pb::tensor_proto::DataType;
use tract_onnx::pb::{GraphProto, NodeProto, TensorProto};
use tract_onnx::prelude::*;
use tract_onnx::tract_hir::internal::TractErrorContext;

/// Its own threads: without them tract runs on one.
static THREADS: LazyLock<Executor> =
    LazyLock::new(|| Executor::multithread_with_name(4, "speech-cleanup"));

/// The outputs, in the order of the fields of [`Scores`].
const OUTPUTS: [&str; 4] = [
    "action_logits",
    "left_punct_proj",
    "right_punct_proj",
    "case_logits",
];

pub const ACTIONS: usize = 15;
pub const PROJECTED: usize = 64;
pub const CASES: usize = 4;

#[derive(Clone)]
pub struct Scores {
    pub action: [f32; ACTIONS],
    /// For the punctuation after the word, with the next word's `right`.
    pub left: [f32; PROJECTED],
    pub right: [f32; PROJECTED],
    pub case: [f32; CASES],
}

pub struct Network(Arc<TypedRunnableModel>);

impl Network {
    pub fn parse(onnx: &[u8]) -> TractResult<Self> {
        let parser = tract_onnx::onnx()
            .with_ignore_value_info(true)
            .with_ignore_output_shapes(true);
        let mut proto = parser.proto_model_for_read(&mut &*onnx)?;
        let graph = proto.graph.as_mut().context("no graph")?;
        keep_outputs(graph)?;
        dequantize(graph)?;

        let mut model = parser.model_for_proto_model(&proto)?;
        let length = model.symbols.sym("length");
        for input in 0..2 {
            let fact =
                InferenceFact::dt_shape(i64::datum_type(), tvec!(1.to_dim(), length.to_dim()));
            model.set_input_fact(input, fact)?;
        }
        Ok(Self(model.into_optimized()?.into_runnable()?))
    }

    pub fn run(&self, ids: &[i64]) -> TractResult<Vec<Scores>> {
        let shape = (1, ids.len());
        let tokens = tract_ndarray::Array2::from_shape_vec(shape, ids.to_vec())?.into_tensor();
        let mask = tract_ndarray::Array2::<i64>::ones(shape).into_tensor();
        let outputs = multithread_tract_scope(THREADS.clone(), || {
            self.0.run(tvec!(tokens.into(), mask.into()))
        })?;
        let heads = outputs
            .iter()
            .map(|head| head.try_as_plain_ram()?.as_slice::<f32>())
            .collect::<TractResult<Vec<_>>>()?;
        (0..ids.len())
            .map(|token| {
                Ok(Scores {
                    action: row(heads[0], token)?,
                    left: row(heads[1], token)?,
                    right: row(heads[2], token)?,
                    case: row(heads[3], token)?,
                })
            })
            .collect()
    }
}

fn row<const N: usize>(head: &[f32], token: usize) -> TractResult<[f32; N]> {
    let row = head.as_chunks::<N>().0.get(token).context("short output")?;
    Ok(*row)
}

fn keep_outputs(graph: &mut GraphProto) -> TractResult<()> {
    graph.output = OUTPUTS
        .iter()
        .map(|name| {
            let output = graph.output.iter().find(|output| output.name == *name);
            output.cloned().with_context(|| format!("no output {name}"))
        })
        .collect::<TractResult<_>>()?;
    Ok(())
}

/// Turn each quantized matrix product back into one of floats, which tract
/// runs many times faster:
/// `DynamicQuantizeLinear → MatMulInteger → Cast → Mul` becomes `MatMul`.
fn dequantize(graph: &mut GraphProto) -> TractResult<()> {
    let producers: HashMap<&str, &NodeProto> = graph
        .node
        .iter()
        .flat_map(|node| {
            node.output
                .iter()
                .map(move |output| (output.as_str(), node))
        })
        .collect();
    let constants: HashMap<&str, &TensorProto> = graph
        .initializer
        .iter()
        .map(|tensor| (tensor.name.as_str(), tensor))
        .collect();
    let constant = |name: &str| constants.get(name).copied().context("no such constant");

    let mut products = Vec::new();
    let mut weights = Vec::new();
    for (index, rescale) in graph.node.iter().enumerate() {
        let made_by = |node: &NodeProto, input: usize, op: &str| {
            let producer = *producers.get(node.input.get(input)?.as_str())?;
            (producer.op_type == op).then_some(producer)
        };
        if rescale.op_type != "Mul" {
            continue;
        }
        let Some(product) =
            made_by(rescale, 0, "Cast").and_then(|cast| made_by(cast, 0, "MatMulInteger"))
        else {
            continue;
        };
        let quantize = made_by(product, 0, "DynamicQuantizeLinear").context("unknown product")?;
        let scales = made_by(rescale, 1, "Mul").context("unknown scales")?;
        let weight = floats(
            constant(&product.input[1])?,
            constant(&product.input[3])?,
            constant(&scales.input[1])?,
        );
        products.push((
            index,
            NodeProto {
                input: vec![quantize.input[0].clone(), weight.name.clone()],
                output: rescale.output.clone(),
                name: rescale.name.clone(),
                op_type: "MatMul".into(),
                ..Default::default()
            },
        ));
        weights.push(weight);
    }
    for (index, product) in products {
        graph.node[index] = product;
    }
    graph.initializer.extend(weights);
    Ok(())
}

/// Signed bytes with a zero point and a scale per column, as floats.
fn floats(quantized: &TensorProto, zeros: &TensorProto, scales: &TensorProto) -> TensorProto {
    let columns = zeros.int32_data.iter().zip(&scales.float_data).cycle();
    #[allow(clippy::cast_precision_loss)] // zero points are bytes
    let raw_data = quantized
        .raw_data
        .iter()
        .zip(columns)
        .flat_map(|(&byte, (&zero, scale))| {
            ((f32::from(byte.cast_signed()) - zero as f32) * scale).to_le_bytes()
        })
        .collect();
    TensorProto {
        dims: quantized.dims.clone(),
        data_type: DataType::Float as i32,
        name: format!("{}_floats", quantized.name),
        raw_data,
        ..Default::default()
    }
}
