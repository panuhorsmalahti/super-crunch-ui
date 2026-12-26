//! WebGL: all particles in one draw call.

use crate::{Particles, canvas};
use super_crunch_ui::js::{JsError, TypedView, queued};
use super_crunch_ui::*;
use super_crunch_ui_api::{Interface, WebGLRenderingContext as Gl};

const VERTEX: &str = "
attribute vec4 particle;
varying vec3 color;
void main() {
    color = vec3(particle.x, 0.6, particle.y);
    gl_Position = vec4(particle.xy * 2.0 - 1.0, 0.0, 1.0);
    gl_PointSize = 2.0;
}";
const FRAGMENT: &str = "
precision mediump float;
varying vec3 color;
void main() { gl_FragColor = vec4(color, 1.0); }";

fn setup(element: NodeRef) -> Result<Gl, JsError> {
    let gl = Gl::wrap(canvas(element)?.get_context("webgl", None)?.object()?);
    let program = gl.create_program()?;
    for (kind, source) in [(Gl::VERTEX_SHADER, VERTEX), (Gl::FRAGMENT_SHADER, FRAGMENT)] {
        let Some(shader) = gl.create_shader(kind)? else { continue };
        gl.shader_source(&shader, source)?;
        gl.compile_shader(&shader)?;
        if let Some(log) = gl.get_shader_info_log(&shader)?.filter(|l| !l.trim_matches(['\0', '\n', ' ']).is_empty()) {
            return Err(JsError::new("ShaderError", log));
        }
        gl.attach_shader(&program, &shader)?;
    }
    gl.link_program(&program)?;
    gl.use_program(Some(&program))?;
    let buffer = gl.create_buffer()?;
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&buffer))?;
    let location = gl.get_attrib_location(&program, "particle")? as u32;
    gl.enable_vertex_attrib_array(location)?;
    gl.vertex_attrib_pointer(location, 4, Gl::FLOAT, false, 0, 0)?;
    gl.clear_color(0.05, 0.07, 0.09, 1.0)?;
    Ok(gl)
}

pub fn view() -> View {
    let element = node_ref();
    let status = signal(String::new());
    const COUNT: usize = 50_000;
    after_update(move || match setup(element) {
        Err(error) => status.set(error.to_string()),
        Ok(gl) => {
            status.set(format!("{COUNT} particles"));
            let mut particles = Particles::new(COUNT);
            frames(move || {
                particles.step();
                let draw = || {
                    // Uploaded straight from wasm memory, without a copy.
                    gl.buffer_data_with_data(Gl::ARRAY_BUFFER, Some(&TypedView(particles.all.as_flattened())), Gl::DYNAMIC_DRAW)?;
                    queued(|| {
                        gl.clear(Gl::COLOR_BUFFER_BIT)?;
                        gl.draw_arrays(Gl::POINTS, 0, COUNT as i32)
                    })
                };
                if let Err(error) = draw() {
                    status.set(error.to_string());
                }
            });
        }
    });
    view! {
        <section>
            <h2>"WebGL"</h2>
            <canvas id="canvas-gl" ref={element} width="640" height="400"/>
            <p><output id="gl-status">{status}</output></p>
        </section>
    }
}
