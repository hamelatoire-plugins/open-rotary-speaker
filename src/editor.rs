//! The window: the speed switch, the knobs, and a picture of the horn's turn. Skeleton only:
//! the design in docs/adr/0001 has the full layout still to come.

use crate::{OpenRotarySpeaker, RotaryParams, Shared};
use egui::{self, Color32, Pos2, Sense, Stroke, Vec2};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, resizable_window::ResizableWindow, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp,
    RepaintNotifier,
};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BACKGROUND: Color32 = Color32::from_rgb(18, 22, 28);
const ACCENT: Color32 = Color32::from_rgb(200, 140, 245);

const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(640.0, 400.0);
const MIN_SIZE: LogicalSize<f32> = LogicalSize::new(560.0, 360.0);

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(editor_state: Arc<EguiEditorState>, params: Arc<RotaryParams>, shared: Arc<Shared>) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_resize_hint(ResizeHint::resizable().with_min_logical_size(MIN_SIZE)),
        RotaryEditor { params, shared, gui: None },
    )
}

pub type Editor = EguiEditor<RotaryEditor>;

pub struct RotaryEditor {
    params: Arc<RotaryParams>,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
}

impl NiceEguiApp for RotaryEditor {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        ctx.set_global_style(style);
        self.gui = Some(gui);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.as_ref() else {
            return;
        };
        let setter = &gui.param_setter();
        let (params, shared) = (&*self.params, &*self.shared);
        ui.ctx().request_repaint();

        ResizableWindow::new("resize")
            .min_size(Vec2::new(MIN_SIZE.width, MIN_SIZE.height))
            .show(ui, |ui| {
                egui::Frame::default().inner_margin(10.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(nice_plug_egui::widgets::ParamSlider::for_param(&params.speed, setter));
                        ui.add_space(12.0);
                        rotor_picture(ui, shared);
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        for (param, label) in [
                            (&params.horn, "Horn"),
                            (&params.drum, "Bass rotor"),
                            (&params.crossover, "Crossover"),
                            (&params.mix, "Mix"),
                            (&params.output, "Output"),
                        ] {
                            ui.vertical(|ui| {
                                ui.label(label);
                                ui.add(nice_plug_egui::widgets::ParamSlider::for_param(param, setter));
                            });
                            ui.add_space(8.0);
                        }
                    });
                });
            });
    }
}

/// A dot on a circle for the horn's turn: the picture the speed setting moves.
fn rotor_picture(ui: &mut egui::Ui, shared: &Shared) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = rect.width() * 0.4;
    painter.circle_stroke(center, radius, Stroke::new(1.0, Color32::from_gray(80)));
    let phase = shared.horn_phase.load(Ordering::Relaxed) * TAU;
    let dot = Pos2::new(center.x + radius * phase.cos(), center.y + radius * phase.sin());
    painter.circle_filled(dot, 5.0, ACCENT);
}
