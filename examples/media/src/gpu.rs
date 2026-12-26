//! WebGPU: the same particles as instanced quads. Falls back to a message where
//! the browser has no WebGPU.

use crate::{Particles, canvas};
use super_crunch_ui::js::{self, JsError, TypedView};
use super_crunch_ui::*;
use super_crunch_ui_api::*;

const SHADER: &str = "
struct Out { @builtin(position) position: vec4f, @location(0) color: vec3f }

@vertex fn vertex(@builtin(vertex_index) i: u32, @location(0) particle: vec4f) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u)) * vec2f(0.006, 0.01);
    var out: Out;
    out.position = vec4f(particle.xy * 2.0 - 1.0 + corner, 0.0, 1.0);
    out.color = vec3f(0.9, particle.x, particle.y);
    return out;
}
@fragment fn fragment(in: Out) -> @location(0) vec4f { return vec4f(in.color, 1.0); }";

const COUNT: usize = 50_000;

struct Renderer {
    device: GPUDevice,
    queue: GPUQueue,
    context: GPUCanvasContext,
    pipeline: GPURenderPipeline,
    buffer: GPUBuffer,
}

async fn setup(element: NodeRef) -> Result<Renderer, JsError> {
    let navigator = js::global().get("navigator")?.object()?;
    if !navigator.has("gpu") {
        return Err(JsError::new("NotSupported", "this browser has no WebGPU"));
    }
    let gpu: GPU = navigator.get_as("gpu")?;
    let adapter = gpu.request_adapter(None)?.await?.ok_or_else(|| JsError::new("NotSupported", "no graphics adapter"))?;
    let device = adapter.request_device(None)?.await?;
    let format = gpu.get_preferred_canvas_format()?;
    let context = GPUCanvasContext::wrap(canvas(element)?.get_context("webgpu", None)?.object()?);
    context.configure(&GPUCanvasConfiguration::new(device.clone(), format))?;

    let module = device.create_shader_module(&GPUShaderModuleDescriptor::new(SHADER))?;
    let particle = GPUVertexBufferLayout::new(16, vec![GPUVertexAttribute::new(GPUVertexFormat::Float32x4, 0, 0)])
        .step_mode(GPUVertexStepMode::Instance);
    let vertex = GPUVertexState::new(module.clone()).buffers(vec![Some(particle)]);
    let pipeline = device.create_render_pipeline(
        &GPURenderPipelineDescriptor::new(vertex, "auto".to_string())
            .fragment(GPUFragmentState::new(vec![Some(GPUColorTargetState::new(format))], module))
            .primitive(GPUPrimitiveState::new().topology(GPUPrimitiveTopology::TriangleStrip)),
    )?;
    let buffer = device.create_buffer(&GPUBufferDescriptor::new(COUNT as u64 * 16, GPUBufferUsage::VERTEX | GPUBufferUsage::COPY_DST))?;
    Ok(Renderer { queue: device.queue()?, device, context, pipeline, buffer })
}

impl Renderer {
    fn draw(&self, particles: &Particles) -> Result<(), JsError> {
        self.queue.write_buffer(&self.buffer, 0, &TypedView(particles.all.as_flattened()), None, None)?;
        let target = self.context.get_current_texture()?.create_view(None)?;
        let attachment = GPURenderPassColorAttachment::new(target, GPULoadOp::Clear, GPUStoreOp::Store)
            .clear_value(vec![0.05, 0.07, 0.09, 1.0]);
        let encoder = self.device.create_command_encoder(None)?;
        let pass = encoder.begin_render_pass(&GPURenderPassDescriptor::new(vec![Some(attachment)]))?;
        pass.set_pipeline(&self.pipeline)?;
        pass.set_vertex_buffer(0, Some(&self.buffer), None, None)?;
        pass.draw(4, Some(COUNT as u32), None, None)?;
        pass.end()?;
        self.queue.submit(&[encoder.finish(None)?])
    }
}

pub fn view() -> View {
    let element = node_ref();
    let status = signal(String::from("starting"));
    after_update(move || {
        spawn(async move {
            let renderer = match setup(element).await {
                Ok(renderer) => renderer,
                Err(error) => return status.set(error.to_string()),
            };
            status.set(format!("{COUNT} particles"));
            // Mistakes in the use of WebGPU are events, not exceptions.
            renderer.device.on("uncapturederror", move |event| {
                let message = event.get("error").and_then(|e| e.object()).and_then(|e| e.get_as::<String>("message"));
                status.set(message.unwrap_or_default());
            });
            let mut particles = Particles::new(COUNT);
            loop {
                next_frame().await;
                particles.step();
                if let Err(error) = renderer.draw(&particles) {
                    return status.set(error.to_string());
                }
            }
        })
    });
    view! {
        <section>
            <h2>"WebGPU"</h2>
            <canvas id="canvas-gpu" ref={element} width="640" height="400"/>
            <p><output id="gpu-status">{status}</output></p>
        </section>
    }
}
