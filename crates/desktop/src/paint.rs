//! Paints the pictures of the video as they come out of the decoder: the graphics card makes the colours.

use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use egui_glow::glow::{self, HasContext};

/// A picture: brightness, and colours at half size.
pub struct Picture {
    pub size: (u32, u32),
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
    /// Whether black is 0 and not 16.
    pub full: bool,
}

/// What a view shows, and what it has in the graphics card.
#[derive(Default)]
pub struct Canvas {
    pub next: Option<Picture>,
    card: Option<Card>,
}

struct Card {
    program: glow::Program,
    nothing: glow::VertexArray,
    textures: [glow::Texture; 2],
    full: bool,
}

const VERTEX: &str = "#version 330 core
out vec2 at;
void main() {
    vec2 p = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    at = vec2(p.x, 1.0 - p.y);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";
// BT.709, the one of the high definition.
const FRAGMENT: &str = "#version 330 core
in vec2 at;
out vec4 colour;
uniform sampler2D light;
uniform sampler2D tint;
uniform bool full;
void main() {
    float y = texture(light, at).r;
    vec2 c = texture(tint, at).rg - 128.0 / 255.0;
    if (!full) { y = (y - 16.0 / 255.0) * 255.0 / 219.0; c *= 255.0 / 224.0; }
    colour = vec4(y + 1.5748 * c.y, y - 0.1873 * c.x - 0.4681 * c.y, y + 1.8556 * c.x, 1.0);
}";

impl Canvas {
    /// Puts it in a place of the window.
    pub fn show(this: &Arc<Mutex<Self>>, ui: &egui::Ui, rect: egui::Rect) {
        let canvas = this.clone();
        let paint = move |_: egui::PaintCallbackInfo, painter: &egui_glow::Painter| {
            canvas.lock().unwrap_or_else(PoisonError::into_inner).paint(painter.gl());
        };
        let callback = Arc::new(egui_glow::CallbackFn::new(paint));
        ui.painter().add(egui::PaintCallback { rect, callback });
    }

    fn paint(&mut self, gl: &glow::Context) {
        if self.card.is_none() {
            match Card::new(gl) {
                Ok(c) => self.card = Some(c),
                Err(e) => return tracing::error!("the graphics card: {e}"),
            }
        }
        let Some(card) = &mut self.card else { return };
        if let Some(p) = self.next.take() {
            card.put(gl, &p);
        }
        card.draw(gl);
    }
}

impl Card {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: egui calls with its context, in its thread.
        unsafe {
            let program = gl.create_program()?;
            for (kind, text) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, text);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let texture = || -> Result<glow::Texture, String> {
                let t = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                for (what, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, what, value as i32);
                }
                Ok(t)
            };
            Ok(Self { program, nothing: gl.create_vertex_array()?, textures: [texture()?, texture()?], full: false })
        }
    }

    fn put(&mut self, gl: &glow::Context, p: &Picture) {
        self.full = p.full;
        let (w, h) = (p.size.0 as i32, p.size.1 as i32);
        let planes = [(glow::R8, glow::RED, w, h, &p.y), (glow::RG8, glow::RG, (w + 1) / 2, (h + 1) / 2, &p.uv)];
        // SAFETY: as in `new`; each plane has the bytes of its size (`decode::copy`).
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (texture, (inside, format, w, h, data)) in self.textures.iter().zip(planes) {
                gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
                let data = glow::PixelUnpackData::Slice(Some(data));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, inside as i32, w, h, 0, format, glow::UNSIGNED_BYTE, data);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
    }

    fn draw(&self, gl: &glow::Context) {
        // SAFETY: as in `new`. egui puts its own state again after a callback.
        unsafe {
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.program));
            for (i, name) in ["light", "tint"].into_iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.textures[i]));
                gl.uniform_1_i32(gl.get_uniform_location(self.program, name).as_ref(), i as i32);
            }
            gl.uniform_1_i32(gl.get_uniform_location(self.program, "full").as_ref(), self.full.into());
            gl.bind_vertex_array(Some(self.nothing));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
            gl.active_texture(glow::TEXTURE0);
            gl.enable(glow::BLEND);
        }
    }

    fn free(&self, gl: &glow::Context) {
        // SAFETY: as in `new`; they are not used after this.
        unsafe {
            self.textures.iter().for_each(|t| gl.delete_texture(*t));
            gl.delete_vertex_array(self.nothing);
            gl.delete_program(self.program);
        }
    }
}

/// Frees what a view that is no longer seen had in the graphics card.
pub fn forget(canvas: &Arc<Mutex<Canvas>>, gl: &glow::Context) {
    if let Some(card) = canvas.lock().unwrap_or_else(PoisonError::into_inner).card.take() {
        card.free(gl);
    }
}
