use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Local, NaiveDateTime};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};
#[cfg(feature = "desktop")]
use image as _;

use crate::config::{CpuType, PlcConfig, write_plc_config};
use crate::domain::{ControlPoint, HistorySample, PlcData, Role, User, format_f1};
use crate::runtime::{BackendHandle, Command, Event};

const LOGIN_IMAGE: &[u8] = include_bytes!("../assets/images/Login.jpg");
const TOP_PANEL_IMAGE: &[u8] = include_bytes!("../assets/images/TopPanel.jpg");
const TANK_IMAGE: &[u8] = include_bytes!("../assets/images/Tank.png");
const BOILER_RUN_IMAGE: &[u8] = include_bytes!("../assets/images/锅炉Run.gif");
const BOILER_STOP_IMAGE: &[u8] = include_bytes!("../assets/images/锅炉Stop.png");
const VALVE_OPEN_IMAGE: &[u8] = include_bytes!("../assets/images/阀门Open.png");
const VALVE_CLOSE_IMAGE: &[u8] = include_bytes!("../assets/images/阀门Close.png");

const TEAL: Color32 = Color32::from_rgb(24, 128, 116);
const AMBER: Color32 = Color32::from_rgb(193, 126, 31);
const INK: Color32 = Color32::from_rgb(30, 42, 44);
const MUTED: Color32 = Color32::from_rgb(94, 108, 110);

pub struct LaunchConfig {
    pub config_path: PathBuf,
    pub plc_config: PlcConfig,
    pub simulated: bool,
    pub read_only: bool,
    pub autostart: bool,
}

impl ScadaApp {
    fn login_ui(&mut self, root: &mut egui::Ui) {
        egui::CentralPanel::default().show(root, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(18.0);
                ui.add(
                    egui::Image::from_bytes("bytes://Login.jpg", LOGIN_IMAGE)
                        .alt_text("SCADA login artwork")
                        .fit_to_exact_size(egui::vec2(430.0, 155.0)),
                );
                ui.add_space(14.0);
                ui.heading(RichText::new("SCADA System").color(INK).size(30.0));
                ui.label(RichText::new("for Clean Energy Heating").color(MUTED));
                ui.add_space(22.0);

                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(24.0)
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        ui.label(RichText::new("Operator").strong().color(INK));
                        let selected_name = self
                            .login
                            .users
                            .get(self.login.selected_user)
                            .map(|user| user.login_name.clone())
                            .unwrap_or_else(|| "No users available".into());
                        egui::ComboBox::from_id_salt("login_user")
                            .selected_text(selected_name)
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                let users = self.login.users.clone();
                                for (index, user) in users.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.login.selected_user,
                                        index,
                                        &user.login_name,
                                    );
                                }
                            });
                        ui.add_space(10.0);
                        ui.label(RichText::new("Password").strong().color(INK));
                        let password = ui.add(
                            egui::TextEdit::singleline(&mut self.login.password)
                                .password(true)
                                .desired_width(f32::INFINITY),
                        );
                        if self.login.focus_password {
                            password.request_focus();
                            if password.has_focus() {
                                self.login.focus_password = false;
                            }
                        }
                        let enter = password.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        ui.add_space(16.0);
                        let button_text = if self.login.loading {
                            "Signing in..."
                        } else {
                            "Login"
                        };
                        let login_clicked = ui
                            .add_enabled(
                                !self.login.loading,
                                egui::Button::new(RichText::new(button_text).strong())
                                    .min_size(egui::vec2(140.0, 38.0)),
                            )
                            .clicked()
                            || enter;

                        if login_clicked {
                            let name = self
                                .login
                                .users
                                .get(self.login.selected_user)
                                .map(|user| user.login_name.clone())
                                .unwrap_or_default();
                            let password = self.login.password.trim().to_owned();
                            if name.trim().is_empty() {
                                self.message("Login Prompt", "Please select a user to log in!");
                            } else if password.is_empty() {
                                self.message("Login Prompt", "Please enter the user password!");
                            } else if self.login.pending_id.is_none() {
                                let request_id = self.request_id();
                                self.login.pending_id = Some(request_id);
                                self.login.loading = true;
                                let _ = self.backend.send(Command::Authenticate {
                                    request_id,
                                    login_name: name,
                                    password,
                                });
                            }
                        }
                    });
                ui.add_space(12.0);
                let mode = if self.simulated {
                    "PLC simulator · in-memory database"
                } else if self.read_only {
                    "SQL Server · PLC read-only"
                } else {
                    "SQL Server · PLC writes enabled"
                };
                ui.label(RichText::new(mode).small().color(MUTED));
            });
        });
    }

    fn main_ui(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        egui::Panel::top("scada_header")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(224, 235, 231))
                    .inner_margin(10.0),
            )
            .show(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::Image::from_bytes("bytes://TopPanel.jpg", TOP_PANEL_IMAGE)
                            .alt_text("SCADA header artwork")
                            .fit_to_exact_size(egui::vec2(140.0, 42.0)),
                    );
                    ui.vertical(|ui| {
                        ui.label(RichText::new("SCADA system for").small().color(MUTED));
                        ui.label(
                            RichText::new("Clean Energy Heating")
                                .size(22.0)
                                .strong()
                                .color(INK),
                        );
                    });
                    status_light(ui, "PLC Connection", self.main.plc_session_open);
                    status_light(ui, "System Status", self.main.data.system_state);
                    ui.separator();
                    if ui.button("Parameter Setting").clicked() {
                        self.parameter_dialog = Some(ParameterDialog {
                            ip: self.plc_config.ip_address.clone(),
                            cpu: self.plc_config.cpu_type,
                            rack: self.plc_config.rack.to_string(),
                            slot: self.plc_config.slot.to_string(),
                        });
                    }
                    if ui.button("History Query").clicked() {
                        let now = Local::now().naive_local();
                        self.history_dialog = Some(HistoryDialog {
                            start: (now - chrono::Duration::hours(2))
                                .format("%Y-%m-%d %H:%M:%S")
                                .to_string(),
                            end: now.format("%Y-%m-%d %H:%M:%S").to_string(),
                            rows: Vec::new(),
                            pending_id: None,
                            queried: false,
                        });
                    }
                    if ui
                        .button("User Management")
                        .on_hover_text("Administrator only")
                        .clicked()
                    {
                        let administrator = self
                            .current_user
                            .as_ref()
                            .is_some_and(|user| user.role_name == Role::Administrator.as_str());
                        if !administrator {
                            self.message(
                                "User Management",
                                "User does not have sufficient permissions!",
                            );
                        } else {
                            let request_id = self.request_id();
                            self.user_dialog = Some(UserDialog {
                                users: Vec::new(),
                                selected: None,
                                login_name: String::new(),
                                login_pwd: String::new(),
                                role: Role::Operator,
                                pending_list_id: Some(request_id),
                                mutation_pending: false,
                            });
                            let _ = self.backend.send(Command::QueryUsers { request_id });
                        }
                    }
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });

        egui::CentralPanel::default().show(root, |ui| {
            ui.horizontal(|ui| {
                if self.simulated {
                    ui.label(RichText::new("SIMULATOR LOOPBACK").strong().color(TEAL));
                } else if self.read_only {
                    ui.label(RichText::new("READ-ONLY").strong().color(AMBER));
                }
                ui.separator();
                ui.label(format!(
                    "PLC {} rack {} slot {} · poll 200 ms",
                    self.plc_config.ip_address, self.plc_config.rack, self.plc_config.slot
                ));
            });
            ui.separator();
            egui::ScrollArea::both().show(ui, |ui| {
                ui.set_min_width(1320.0);
                ui.horizontal_top(|ui| {
                    self.process_column(ui);
                    ui.separator();
                    self.metrics_column(ui);
                    ui.separator();
                    self.pump_controls(ui);
                });
            });
        });
    }

    fn process_column(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(300.0);
            ui.label(RichText::new("Water Tank").strong().color(INK));
            ui.add(
                egui::Image::from_bytes("bytes://Tank.png", TANK_IMAGE)
                    .alt_text("Water tank")
                    .fit_to_exact_size(egui::vec2(250.0, 220.0)),
            );
            level_bar(ui, "Tank level", self.main.data.level_tank, 0.0, 100.0, "%");
            ui.add_space(10.0);
            ui.label(RichText::new("Boiler").strong().color(INK));
            let boiler_image = if self.main.data.system_state {
                egui::Image::from_bytes("bytes://boiler-run.gif", BOILER_RUN_IMAGE)
                    .alt_text("Boiler running")
            } else {
                egui::Image::from_bytes("bytes://boiler-stop.png", BOILER_STOP_IMAGE)
                    .alt_text("Boiler stopped")
            };
            ui.add(boiler_image.fit_to_exact_size(egui::vec2(180.0, 135.0)));
            level_bar(
                ui,
                "Boiler water level",
                self.main.data.level_boiler,
                0.0,
                100.0,
                "%",
            );
        });
    }

    fn metrics_column(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new("Live Process Values")
                    .strong()
                    .size(18.0)
                    .color(INK),
            );
            egui::Grid::new("metrics_grid")
                .num_columns(2)
                .spacing([24.0, 8.0])
                .show(ui, |ui| {
                    metric_bar(
                        ui,
                        "Inlet Pressure",
                        self.main.data.pressure_in,
                        0.0,
                        18.0,
                        "Bar",
                    );
                    metric_bar(
                        ui,
                        "Outlet Pressure",
                        self.main.data.pressure_out,
                        0.0,
                        20.0,
                        "Bar",
                    );
                    ui.end_row();
                    metric_bar(
                        ui,
                        "Inlet Temperature",
                        self.main.data.temp_in,
                        0.0,
                        100.0,
                        "°C",
                    );
                    metric_bar(
                        ui,
                        "Outlet Temperature",
                        self.main.data.temp_out,
                        0.0,
                        100.0,
                        "°C",
                    );
                    ui.end_row();
                    metric_bar(
                        ui,
                        "Boiler Pressure",
                        self.main.data.pressure_boiler,
                        0.0,
                        20.0,
                        "Bar",
                    );
                    metric_bar(
                        ui,
                        "Boiler Temperature",
                        self.main.data.temp_boiler,
                        0.0,
                        100.0,
                        "°C",
                    );
                    ui.end_row();
                });
            ui.add_space(16.0);
            ui.label(
                RichText::new("System Control")
                    .strong()
                    .size(18.0)
                    .color(INK),
            );
            ui.horizontal(|ui| {
                let can_start = !self.main.plc_session_open && !self.main.start_pending;
                if ui
                    .add_enabled(can_start, egui::Button::new("System Start"))
                    .clicked()
                {
                    self.main.start_pending = true;
                    let _ = self.backend.send(Command::Start {
                        config: self.plc_config.clone(),
                    });
                }
                if ui
                    .add_enabled(
                        self.main.plc_session_open || self.main.timer_running,
                        egui::Button::new("System Stop"),
                    )
                    .clicked()
                {
                    let _ = self.backend.send(Command::Stop);
                }
            });
            ui.label(
                RichText::new(if self.main.timer_running {
                    "Acquisition active"
                } else if self.main.plc_session_open {
                    "Acquisition interrupted — use System Stop before reconnecting"
                } else {
                    "Acquisition stopped"
                })
                .small()
                .color(MUTED),
            );
        });
    }

    fn pump_controls(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(360.0);
            ui.label(
                RichText::new("Pump & Valve Controls")
                    .strong()
                    .size(18.0)
                    .color(INK),
            );
            let enabled = !self.read_only;
            pump_control_row(
                ui,
                "Inlet Pump",
                &self.main.data.feed_pump_state,
                enabled,
                ControlPoint::FeedPump,
                &self.backend,
            );
            pump_control_row(
                ui,
                "Water Filling Pump",
                &self.main.data.add_pump_state,
                enabled,
                ControlPoint::AddPump,
                &self.backend,
            );
            pump_control_row(
                ui,
                "Gas Pump",
                &self.main.data.air_pump_state,
                enabled,
                ControlPoint::AirPump,
                &self.backend,
            );
            pump_control_row(
                ui,
                "Circulation Pump",
                &self.main.data.circle_pump_state,
                enabled,
                ControlPoint::CirclePump,
                &self.backend,
            );
            ui.separator();
            ui.label(RichText::new("Water Outlet Valve").strong().color(INK));
            let valve_image = if self.main.data.out_valve_state {
                egui::Image::from_bytes("bytes://valve-open.png", VALVE_OPEN_IMAGE)
                    .alt_text("Water outlet valve")
                    .sense(egui::Sense::click())
            } else {
                egui::Image::from_bytes("bytes://valve-close.png", VALVE_CLOSE_IMAGE)
                    .alt_text("Water outlet valve")
                    .sense(egui::Sense::click())
            };
            let valve_response = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.add(valve_image.fit_to_exact_size(egui::vec2(85.0, 110.0)))
                })
                .inner;
            if valve_response.double_clicked() {
                self.prompt_outlet_valve_toggle();
            }
            ui.label(
                RichText::new(if self.main.data.out_valve_state {
                    "Opened"
                } else {
                    "Closed"
                })
                .strong()
                .color(if self.main.data.out_valve_state {
                    TEAL
                } else {
                    MUTED
                }),
            );
            if self.read_only {
                ui.label(
                    RichText::new("State-changing writes require explicit authorization.")
                        .small()
                        .color(AMBER),
                );
            }
        });
    }

    fn prompt_outlet_valve_toggle(&mut self) {
        let next = !self.main.data.out_valve_state;
        let action = if next { "open" } else { "close" };
        self.confirm_message(
            format!("{action} outlet valve"),
            format!("Do you want to {action} outlet valve?"),
            Command::Control {
                point: ControlPoint::OutletValve,
                state: next,
            },
        );
    }
}

pub fn configure(cc: &eframe::CreationContext<'_>) {
    egui_extras::install_image_loaders(&cc.egui_ctx);
    cc.egui_ctx.set_theme(egui::Theme::Light);
    let mut style = (*cc.egui_ctx.style_of(egui::Theme::Light)).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.visuals.panel_fill = Color32::from_rgb(242, 245, 243);
    style.visuals.window_fill = Color32::from_rgb(249, 250, 248);
    style.visuals.extreme_bg_color = Color32::from_rgb(229, 234, 231);
    cc.egui_ctx.set_style_of(egui::Theme::Light, style);

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\msyh.ttc") {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "system-cjk".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("system-cjk".into());
        }
        cc.egui_ctx.set_fonts(fonts);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Login,
    Main,
}

struct LoginState {
    users: Vec<User>,
    selected_user: usize,
    password: String,
    loading: bool,
    pending_id: Option<u64>,
    error: Option<String>,
    focus_password: bool,
}

impl Default for LoginState {
    fn default() -> Self {
        Self {
            users: Vec::new(),
            selected_user: 0,
            password: String::new(),
            loading: true,
            pending_id: None,
            error: None,
            focus_password: true,
        }
    }
}

#[derive(Default)]
struct MainState {
    data: PlcData,
    plc_session_open: bool,
    timer_running: bool,
    start_pending: bool,
}

struct MessageDialog {
    title: String,
    text: String,
    confirm: Option<Command>,
}

struct ParameterDialog {
    ip: String,
    cpu: CpuType,
    rack: String,
    slot: String,
}

struct HistoryDialog {
    start: String,
    end: String,
    rows: Vec<HistorySample>,
    pending_id: Option<u64>,
    queried: bool,
}

struct UserDialog {
    users: Vec<User>,
    selected: Option<usize>,
    login_name: String,
    login_pwd: String,
    role: Role,
    pending_list_id: Option<u64>,
    mutation_pending: bool,
}

pub struct ScadaApp {
    backend: BackendHandle,
    config_path: PathBuf,
    plc_config: PlcConfig,
    simulated: bool,
    read_only: bool,
    autostart: bool,
    view: View,
    login: LoginState,
    main: MainState,
    parameter_dialog: Option<ParameterDialog>,
    history_dialog: Option<HistoryDialog>,
    user_dialog: Option<UserDialog>,
    message: Option<MessageDialog>,
    next_request: u64,
    current_user: Option<User>,
}

impl ScadaApp {
    pub fn new(backend: BackendHandle, launch: LaunchConfig) -> Self {
        let request_id = 1;
        let _ = backend.send(Command::QueryUsers { request_id });
        Self {
            backend,
            config_path: launch.config_path,
            plc_config: launch.plc_config,
            simulated: launch.simulated,
            read_only: launch.read_only,
            autostart: launch.autostart,
            view: View::Login,
            login: LoginState {
                pending_id: Some(request_id),
                ..LoginState::default()
            },
            main: MainState::default(),
            parameter_dialog: None,
            history_dialog: None,
            user_dialog: None,
            message: None,
            next_request: request_id + 1,
            current_user: None,
        }
    }

    fn request_id(&mut self) -> u64 {
        let id = self.next_request;
        self.next_request += 1;
        id
    }

    fn message(&mut self, title: impl Into<String>, text: impl Into<String>) {
        self.message = Some(MessageDialog {
            title: title.into(),
            text: text.into(),
            confirm: None,
        });
    }

    fn confirm_message(
        &mut self,
        title: impl Into<String>,
        text: impl Into<String>,
        command: Command,
    ) {
        self.message = Some(MessageDialog {
            title: title.into(),
            text: text.into(),
            confirm: Some(command),
        });
    }

    fn refresh_users(&mut self) {
        let request_id = self.request_id();
        match self.backend.send(Command::QueryUsers { request_id }) {
            Ok(()) => {
                if let Some(dialog) = self.user_dialog.as_mut() {
                    dialog.pending_list_id = Some(request_id);
                } else {
                    self.login.pending_id = Some(request_id);
                    self.login.loading = true;
                }
            }
            Err(error) => self.message("User Management", error.to_string()),
        }
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Users { request_id, result } => self.handle_users(request_id, result),
            Event::Authenticated { request_id, result } => {
                if self.login.pending_id != Some(request_id) {
                    return;
                }
                self.login.pending_id = None;
                self.login.loading = false;
                match result {
                    Ok(Some(user)) => {
                        self.current_user = Some(user);
                        self.view = View::Main;
                        self.login.password.clear();
                        if self.autostart && !self.main.start_pending && !self.main.plc_session_open
                        {
                            self.main.start_pending = true;
                            let _ = self.backend.send(Command::Start {
                                config: self.plc_config.clone(),
                            });
                        }
                    }
                    Ok(None) => self.message("Login Prompt", "Incorrect username or password!"),
                    Err(error) => self.message("Login Prompt", error),
                }
            }
            Event::Started => {
                self.main.start_pending = false;
                self.main.plc_session_open = true;
                self.main.timer_running = true;
            }
            Event::Stopped => {
                self.main.plc_session_open = false;
                self.main.timer_running = false;
                self.main.start_pending = false;
                self.main.data = PlcData::default();
            }
            Event::Data(data) => self.main.data = data,
            Event::ReadInterrupted(error) => {
                let starting = self.main.start_pending;
                self.main.start_pending = false;
                self.main.timer_running = false;
                self.message(
                    if starting {
                        "System Start"
                    } else {
                        "Read Interrupted"
                    },
                    error,
                );
            }
            Event::ControlFinished { point, result, .. } => {
                if let Err(error) = result {
                    self.message(format!("{} Control", point.name()), error);
                }
            }
            Event::UserAdded { result, .. }
            | Event::UserModified { result, .. }
            | Event::UserDeleted { result, .. } => self.handle_user_mutation(result),
            Event::History { request_id, result } => self.handle_history(request_id, result),
            Event::Fatal(error) => self.message("SCADA Fatal Error", error),
        }
    }

    fn handle_users(&mut self, request_id: u64, result: Result<Vec<User>, String>) {
        if self.login.pending_id == Some(request_id) {
            self.login.pending_id = None;
            self.login.loading = false;
            match result {
                Ok(users) if users.is_empty() => self.message(
                    "Login Prompt",
                    "No available login user. Please contact the administrator!",
                ),
                Ok(users) => {
                    self.login.users = users;
                    self.login.selected_user = 0;
                }
                Err(error) => {
                    self.login.error = Some(error.clone());
                    self.message("Login Prompt", error);
                }
            }
            return;
        }
        let matches_dialog = self
            .user_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.pending_list_id == Some(request_id));
        if matches_dialog && let Some(dialog) = self.user_dialog.as_mut() {
            dialog.pending_list_id = None;
            match result {
                Ok(users) => {
                    dialog.users = users;
                    if dialog.users.is_empty() {
                        dialog.selected = None;
                    } else if dialog.selected.is_none() {
                        dialog.selected = Some(0);
                        fill_user_form(dialog);
                    }
                }
                Err(error) => self.message("User Management", error),
            }
        }
    }

    fn handle_user_mutation(&mut self, result: Result<u64, String>) {
        let pending = self
            .user_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.mutation_pending);
        if !pending {
            return;
        }
        if let Some(dialog) = self.user_dialog.as_mut() {
            dialog.mutation_pending = false;
        }
        match result {
            Ok(1) => self.refresh_users(),
            Ok(_) => self.message("User Management", "The user operation failed!"),
            Err(error) => self.message("User Management", error),
        }
    }

    fn handle_history(&mut self, request_id: u64, result: Result<Vec<HistorySample>, String>) {
        let matches = self
            .history_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.pending_id == Some(request_id));
        if !matches {
            return;
        }
        match result {
            Ok(rows) if rows.is_empty() => {
                if let Some(dialog) = self.history_dialog.as_mut() {
                    dialog.pending_id = None;
                    dialog.queried = true;
                    dialog.rows.clear();
                }
                self.message("Data query", "No data found for this time period.");
            }
            Ok(rows) => {
                if let Some(dialog) = self.history_dialog.as_mut() {
                    dialog.pending_id = None;
                    dialog.queried = true;
                    dialog.rows = rows;
                }
            }
            Err(error) => self.message("Data query", error),
        }
    }
}

impl ScadaApp {
    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(message) = self.message.as_ref() {
            let mut open = true;
            let mut close = false;
            egui::Window::new(&message.title)
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(&message.text);
                    ui.add_space(12.0);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
            if close || !open {
                if close {
                    let command = self.message.take().and_then(|dialog| dialog.confirm);
                    if let Some(command) = command {
                        let _ = self.backend.send(command);
                    }
                } else {
                    self.message = None;
                }
            }
        }
        self.parameter_dialog_ui(ctx);
        self.history_dialog_ui(ctx);
        self.user_dialog_ui(ctx);
    }

    fn parameter_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.parameter_dialog.as_mut() else {
            return;
        };
        let mut open = true;
        let mut close = false;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Parameter Settings")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                egui::Grid::new("param_grid").num_columns(2).show(ui, |ui| {
                    ui.label("IP Address:");
                    ui.text_edit_singleline(&mut dialog.ip);
                    ui.end_row();
                    ui.label("CPU Type:");
                    egui::ComboBox::from_id_salt("cpu_type")
                        .selected_text(dialog.cpu.as_str())
                        .show_ui(ui, |ui| {
                            for cpu in CpuType::ALL {
                                ui.selectable_value(&mut dialog.cpu, cpu, cpu.as_str());
                            }
                        });
                    ui.end_row();
                    ui.label("Rack:");
                    ui.text_edit_singleline(&mut dialog.rack);
                    ui.end_row();
                    ui.label("Slot:");
                    ui.text_edit_singleline(&mut dialog.slot);
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    save = ui.button("Setup Completed").clicked();
                    cancel = ui.button("Cancel Setup").clicked();
                });
            });
        if save {
            let parsed = dialog
                .rack
                .trim()
                .parse::<i16>()
                .ok()
                .zip(dialog.slot.trim().parse::<i16>().ok());
            let Some((rack, slot)) = parsed else {
                self.message("Parameter Write", "Rack and Slot must be Int16 values.");
                return;
            };
            let next = PlcConfig {
                ip_address: dialog.ip.trim().to_owned(),
                cpu_type: dialog.cpu,
                rack,
                slot,
            };
            match write_plc_config(&self.config_path, &next) {
                Ok(()) => {
                    self.plc_config = next;
                    self.message("Parameter Write", "PLC Parameter Write Successful");
                    close = true;
                }
                Err(error) => self.message(
                    "Parameter Write",
                    format!("PLC Parameter Write Failed: {error}"),
                ),
            }
        }
        if cancel || !open {
            close = true;
        }
        if close {
            self.parameter_dialog = None;
        }
    }

    fn history_dialog_ui(&mut self, ctx: &egui::Context) {
        let request_id = self.request_id();
        let Some(dialog) = self.history_dialog.as_mut() else {
            return;
        };
        let mut open = true;
        let mut query = false;
        egui::Window::new("System Data Monitoring — History Query")
            .open(&mut open)
            .default_size(egui::vec2(980.0, 560.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Start:");
                    ui.text_edit_singleline(&mut dialog.start);
                    ui.label("End:");
                    ui.text_edit_singleline(&mut dialog.end);
                    query = ui
                        .add_enabled(dialog.pending_id.is_none(), egui::Button::new("Query"))
                        .clicked();
                });
                ui.label(
                    RichText::new("Timestamp format: YYYY-MM-DD HH:MM:SS")
                        .small()
                        .color(MUTED),
                );
                ui.separator();
                if dialog.rows.is_empty() {
                    ui.label(if dialog.queried {
                        "No rows in the displayed result."
                    } else {
                        "Choose a range and run Query."
                    });
                } else {
                    history_table(ui, &dialog.rows);
                }
            });
        if query {
            let parsed = NaiveDateTime::parse_from_str(dialog.start.trim(), "%Y-%m-%d %H:%M:%S")
                .ok()
                .zip(NaiveDateTime::parse_from_str(dialog.end.trim(), "%Y-%m-%d %H:%M:%S").ok());
            let Some((start, end)) = parsed else {
                self.message("Data query", "Timestamp format must be YYYY-MM-DD HH:MM:SS");
                return;
            };
            if start > end {
                self.message(
                    "Data query",
                    "The start time cannot be later than the end time!",
                );
                return;
            }
            dialog.pending_id = Some(request_id);
            let _ = self.backend.send(Command::QueryHistory {
                request_id,
                start,
                end,
            });
        }
        if !open {
            self.history_dialog = None;
        }
    }
}

impl ScadaApp {
    fn user_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.user_dialog.as_mut() else {
            return;
        };
        let mut open = true;
        let mut action: Option<&'static str> = None;
        egui::Window::new("User Management")
            .open(&mut open)
            .default_size(egui::vec2(760.0, 520.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Username:");
                    ui.text_edit_singleline(&mut dialog.login_name);
                    ui.label("Password:");
                    ui.text_edit_singleline(&mut dialog.login_pwd);
                    ui.label("Role:");
                    egui::ComboBox::from_id_salt("role")
                        .selected_text(dialog.role.as_str())
                        .show_ui(ui, |ui| {
                            for role in Role::ALL {
                                ui.selectable_value(&mut dialog.role, role, role.as_str());
                            }
                        });
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!dialog.mutation_pending, egui::Button::new("Add User"))
                        .clicked()
                    {
                        action = Some("add");
                    }
                    if ui
                        .add_enabled(
                            !dialog.mutation_pending && dialog.selected.is_some(),
                            egui::Button::new("Modify User"),
                        )
                        .clicked()
                    {
                        action = Some("modify");
                    }
                    if ui
                        .add_enabled(
                            !dialog.mutation_pending && dialog.selected.is_some(),
                            egui::Button::new("Delete User"),
                        )
                        .clicked()
                    {
                        action = Some("delete");
                    }
                });
                ui.separator();
                if dialog.users.is_empty() {
                    ui.label(if dialog.pending_list_id.is_some() {
                        "Loading users..."
                    } else {
                        "No users."
                    });
                } else {
                    let mut selected = dialog.selected;
                    TableBuilder::new(ui)
                        .id_salt("users_table")
                        .striped(true)
                        .column(Column::remainder())
                        .column(Column::remainder())
                        .column(Column::remainder())
                        .column(Column::remainder())
                        .header(22.0, |mut header| {
                            for title in ["Username", "Password", "Role", "LoginId"] {
                                header.col(|ui| {
                                    ui.strong(title);
                                });
                            }
                        })
                        .body(|mut body| {
                            for (index, user) in dialog.users.iter().enumerate() {
                                body.row(24.0, |mut row| {
                                    row.set_selected(selected == Some(index));
                                    for value in [
                                        user.login_name.as_str(),
                                        user.login_pwd.as_str(),
                                        user.role_name.as_str(),
                                    ] {
                                        row.col(|ui| {
                                            if ui.selectable_label(false, value).clicked() {
                                                selected = Some(index);
                                            }
                                        });
                                    }
                                    row.col(|ui| {
                                        if ui
                                            .selectable_label(false, user.login_id.to_string())
                                            .clicked()
                                        {
                                            selected = Some(index);
                                        }
                                    });
                                });
                            }
                        });
                    if selected != dialog.selected {
                        dialog.selected = selected;
                        fill_user_form(dialog);
                    }
                }
            });

        if let Some(action) = action {
            self.perform_user_action(action);
        }
        if !open {
            self.user_dialog = None;
        }
    }

    fn perform_user_action(&mut self, action: &str) {
        let validation = {
            let Some(dialog) = self.user_dialog.as_ref() else {
                return;
            };
            if dialog.login_name.trim().is_empty() {
                Err(("User Management", "Username cannot be empty!"))
            } else if dialog.login_pwd.trim().is_empty() {
                Err(("User Management", "Password cannot be empty!"))
            } else if action == "add"
                && dialog
                    .users
                    .iter()
                    .any(|user| user.login_name == dialog.login_name.trim())
            {
                Err(("Add User", "The username already exists!"))
            } else if action == "modify"
                && dialog
                    .selected
                    .is_some_and(|index| dialog.users[index].login_name != dialog.login_name.trim())
                && dialog
                    .users
                    .iter()
                    .any(|user| user.login_name == dialog.login_name.trim())
            {
                Err(("Modify User", "The username already exists!"))
            } else if matches!(action, "modify" | "delete") && dialog.selected.is_none() {
                Err(("User Management", "Select a user first."))
            } else {
                Ok(())
            }
        };
        if let Err((title, text)) = validation {
            self.message(title, text);
            return;
        }
        let request_id = self.request_id();
        let Some(dialog) = self.user_dialog.as_mut() else {
            return;
        };
        let requested_name = dialog.login_name.trim().to_owned();
        let selected = dialog.selected;
        let command = match action {
            "add" => Command::AddUser {
                request_id,
                user: User {
                    login_id: 0,
                    login_name: requested_name,
                    login_pwd: dialog.login_pwd.trim().to_owned(),
                    role_name: dialog.role.as_str().to_owned(),
                },
            },
            "modify" => {
                let current = &dialog.users[selected.unwrap()];
                Command::ModifyUser {
                    request_id,
                    user: User {
                        login_id: current.login_id,
                        login_name: requested_name,
                        login_pwd: dialog.login_pwd.trim().to_owned(),
                        role_name: dialog.role.as_str().to_owned(),
                    },
                }
            }
            "delete" => Command::DeleteUser {
                request_id,
                login_id: dialog.users[selected.unwrap()].login_id,
            },
            _ => return,
        };
        dialog.mutation_pending = true;
        let _ = self.backend.send(command);
    }
}

impl eframe::App for ScadaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Some(event) = self.backend.try_recv() {
            self.handle_event(event);
        }
        match self.view {
            View::Login => self.login_ui(ui),
            View::Main => self.main_ui(ui),
        }
        self.dialogs(&ctx);
        ctx.request_repaint_after(Duration::from_millis(33));
    }
}

impl Drop for ScadaApp {
    fn drop(&mut self) {
        let _ = self.backend.send(Command::Stop);
    }
}

fn fill_user_form(dialog: &mut UserDialog) {
    if let Some(user) = dialog.selected.and_then(|index| dialog.users.get(index)) {
        dialog.login_name = user.login_name.clone();
        dialog.login_pwd = user.login_pwd.clone();
        dialog.role = Role::parse(&user.role_name).unwrap_or(Role::Operator);
    }
}

fn status_light(ui: &mut egui::Ui, label: &str, active: bool) {
    ui.allocate_ui_with_layout(
        egui::vec2(110.0, 44.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_width(110.0);
            ui.label(RichText::new("●").size(26.0).color(if active {
                TEAL
            } else {
                Color32::GRAY
            }));
            ui.add(
                egui::Label::new(RichText::new(label).small().color(MUTED))
                    .wrap_mode(egui::TextWrapMode::Extend),
            );
        },
    );
}

fn level_bar(ui: &mut egui::Ui, label: &str, value: f32, min: f32, max: f32, unit: &str) {
    let ratio = ((value - min) / (max - min)).clamp(0.0, 1.0);
    ui.label(format!("{label}: {} {unit}", format_f1(value)));
    ui.add(egui::ProgressBar::new(ratio).desired_width(230.0));
}

fn metric_bar(ui: &mut egui::Ui, label: &str, value: f32, min: f32, max: f32, unit: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).small().color(MUTED));
        let ratio = ((value - min) / (max - min)).clamp(0.0, 1.0);
        ui.add(
            egui::ProgressBar::new(ratio)
                .desired_width(190.0)
                .text(format!("{} {unit}", format_f1(value))),
        );
    });
}

fn pump_control_row(
    ui: &mut egui::Ui,
    title: &str,
    running: &bool,
    writes_enabled: bool,
    point: ControlPoint,
    backend: &BackendHandle,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).strong().color(INK));
            ui.label(
                RichText::new(if *running { "RUNNING" } else { "STOPPED" })
                    .strong()
                    .color(if *running { TEAL } else { MUTED }),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if *running { "Switch OFF" } else { "Switch ON" };
            if ui
                .add_enabled(writes_enabled, egui::Button::new(label))
                .clicked()
            {
                let _ = backend.send(Command::Control {
                    point,
                    state: !*running,
                });
            }
        });
    });
}

fn history_table(ui: &mut egui::Ui, rows: &[HistorySample]) {
    let widths = [150.0, 78.0, 78.0, 78.0, 78.0, 92.0, 92.0, 82.0, 78.0];
    let mut table = TableBuilder::new(ui)
        .id_salt("history_table")
        .striped(true)
        .column(Column::exact(40.0));
    for width in widths {
        table = table.column(Column::exact(width));
    }
    table
        .header(24.0, |mut header| {
            header.col(|ui| {
                ui.strong("#");
            });
            for title in [
                "InsertTime",
                "PressureIn",
                "PressureOut",
                "TempIn",
                "TempOut",
                "PressureBoiler",
                "LevelBoiler",
                "TempBoiler",
                "LevelTank",
            ] {
                header.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(24.0, rows.len(), |mut row| {
                let index = row.index();
                let sample = &rows[index];
                row.col(|ui| {
                    ui.label((index + 1).to_string());
                });
                for value in [
                    &sample.insert_time,
                    &sample.pressure_in,
                    &sample.pressure_out,
                    &sample.temp_in,
                    &sample.temp_out,
                    &sample.pressure_boiler,
                    &sample.level_boiler,
                    &sample.temp_boiler,
                    &sample.level_tank,
                ] {
                    row.col(|ui| {
                        ui.label(value);
                    });
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use std::thread;

    use eframe::egui::accesskit::Role as AccessRole;
    use egui_kittest::{Harness, kittest::Queryable};

    use super::*;
    use crate::config::read_plc_config;
    use crate::database::MemoryRepository;
    use crate::domain::PersistedSample;
    use crate::runtime;

    fn fixture() -> (
        tempfile::TempDir,
        Arc<MemoryRepository>,
        Harness<'static, ScadaApp>,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let repository = Arc::new(MemoryRepository::new(vec![User {
            login_id: 10000,
            login_name: "FixtureAdmin".into(),
            login_pwd: "fixture-pass".into(),
            role_name: Role::Administrator.as_str().into(),
        }]));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(repository.insert_historical_fixture(
            Local::now().naive_local() - chrono::Duration::minutes(5),
            PersistedSample {
                pressure_in: 4.8,
                pressure_out: 4.2,
                temp_in: 21.5,
                temp_out: 48.2,
                pressure_boiler: 3.6,
                level_boiler: 62.0,
                temp_boiler: 66.4,
                level_tank: 73.0,
            },
        ));
        let backend = runtime::start(repository.clone(), None, false);
        let launch = LaunchConfig {
            config_path: directory.path().join("PLCinfo.ini"),
            plc_config: PlcConfig::default(),
            simulated: true,
            read_only: false,
            autostart: false,
        };
        let harness = Harness::builder()
            .with_size(egui::vec2(1422.0, 1000.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_eframe(move |cc| {
                configure(cc);
                ScadaApp::new(backend, launch)
            });
        (directory, repository, harness)
    }

    fn simulator_fixture() -> (
        tempfile::TempDir,
        s7comm::server::Memory,
        Harness<'static, ScadaApp>,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let repository = Arc::new(MemoryRepository::new(vec![User {
            login_id: 10000,
            login_name: "FixtureAdmin".into(),
            login_pwd: "fixture-pass".into(),
            role_name: Role::Administrator.as_str().into(),
        }]));
        let memory = s7comm::server::Memory::new();
        memory.add_db(1, 256);
        let mut bytes = [0_u8; 36];
        bytes[0] = 0b0000_0011;
        bytes[2] = 1;
        bytes[4..8].copy_from_slice(&4.8_f32.to_be_bytes());
        memory.write(s7comm::Area::DataBlock(1), 0, &bytes).unwrap();
        let backend = runtime::start(repository, Some(memory.clone()), false);
        let launch = LaunchConfig {
            config_path: directory.path().join("PLCinfo.ini"),
            plc_config: PlcConfig::default(),
            simulated: true,
            read_only: false,
            autostart: true,
        };
        let harness = Harness::builder()
            .with_size(egui::vec2(1422.0, 1000.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_eframe(move |cc| {
                configure(cc);
                ScadaApp::new(backend, launch)
            });
        (directory, memory, harness)
    }

    fn settle(harness: &mut Harness<'_, ScadaApp>) {
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(12));
            harness.step();
        }
        harness.run_ok();
    }

    fn login(harness: &mut Harness<'_, ScadaApp>) {
        settle(harness);
        let password = harness.get_by_role(AccessRole::PasswordInput);
        password.focus();
        password.type_text("fixture-pass");
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Login")
            .click();
        harness.run();
        settle(harness);
        assert_eq!(harness.state().view, View::Main);
        assert_eq!(
            harness.state().current_user.as_ref().unwrap().login_id,
            10000
        );
    }

    #[test]
    fn ui_login_main_parameter_history_and_user_crud() {
        let (directory, _repository, mut harness) = fixture();
        login(&mut harness);

        // Parameter dialog: edit model values, then activate the real UI button.
        harness
            .get_by_role_and_label(AccessRole::Button, "Parameter Setting")
            .click();
        harness.run();
        let dialog = harness.state_mut().parameter_dialog.as_mut().unwrap();
        dialog.ip = "127.0.0.9".into();
        dialog.cpu = CpuType::S71200;
        dialog.rack = "1".into();
        dialog.slot = "2".into();
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Setup Completed")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(harness.state().plc_config.rack, 1);
        assert_eq!(harness.state().plc_config.slot, 2);
        assert_eq!(
            harness.state().message.as_ref().unwrap().title,
            "Parameter Write"
        );
        harness
            .get_by_role_and_label(AccessRole::Button, "OK")
            .click();
        harness.run();

        // History dialog sends the repository query and populates the table.
        harness
            .get_by_role_and_label(AccessRole::Button, "History Query")
            .click();
        harness.run();
        let history = harness.state_mut().history_dialog.as_mut().unwrap();
        history.start = Local::now()
            .naive_local()
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        history.end = (Local::now().naive_local() - chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Query")
            .click();
        harness.run();
        assert_eq!(
            harness.state().message.as_ref().unwrap().text,
            "The start time cannot be later than the end time!"
        );
        harness
            .get_by_role_and_label(AccessRole::Button, "OK")
            .click();
        harness.run();
        harness.state_mut().history_dialog.as_mut().unwrap().start = (Local::now().naive_local()
            - chrono::Duration::hours(2))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
        harness.state_mut().history_dialog.as_mut().unwrap().end = Local::now()
            .naive_local()
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Query")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(
            harness.state().history_dialog.as_ref().unwrap().rows.len(),
            1
        );
        harness.state_mut().history_dialog = None;
        harness.run();

        // Administrator opens User Management, adds, modifies, and deletes via UI actions.
        harness
            .get_by_role_and_label(AccessRole::Button, "User Management")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(harness.state().user_dialog.as_ref().unwrap().users.len(), 1);

        let dialog = harness.state_mut().user_dialog.as_mut().unwrap();
        dialog.login_name = "NewOperator".into();
        dialog.login_pwd = "operator-pass".into();
        dialog.role = Role::Operator;
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Add User")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(harness.state().user_dialog.as_ref().unwrap().users.len(), 2);

        let dialog = harness.state_mut().user_dialog.as_mut().unwrap();
        dialog.selected = Some(0);
        dialog.login_name = "RenamedAdmin".into();
        dialog.login_pwd = "renamed-pass".into();
        dialog.role = Role::Administrator;
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Modify User")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(
            harness.state().user_dialog.as_ref().unwrap().users[0].login_name,
            "RenamedAdmin"
        );

        harness.state_mut().user_dialog.as_mut().unwrap().selected = Some(1);
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "Delete User")
            .click();
        harness.run();
        settle(&mut harness);
        assert_eq!(harness.state().user_dialog.as_ref().unwrap().users.len(), 1);

        harness.state_mut().user_dialog = None;
        harness.state_mut().current_user.as_mut().unwrap().role_name =
            Role::Operator.as_str().into();
        harness.run();
        harness
            .get_by_role_and_label(AccessRole::Button, "User Management")
            .click();
        harness.run();
        assert!(harness.state().user_dialog.is_none());
        assert_eq!(
            harness.state().message.as_ref().unwrap().text,
            "User does not have sufficient permissions!"
        );

        let saved = read_plc_config(&directory.path().join("PLCinfo.ini")).unwrap();
        assert_eq!(saved.cpu_type, CpuType::S71200);
        assert_eq!(saved.ip_address, "127.0.0.9");
    }

    #[test]
    fn ui_controls_execute_loopback_pulses_and_system_stop_resets_view() {
        let (_directory, memory, mut harness) = simulator_fixture();
        login(&mut harness);
        settle(&mut harness);

        assert!(harness.state().main.plc_session_open);
        assert!(harness.state().main.timer_running);
        assert_eq!(harness.state().main.data.pressure_in, 4.8);
        assert!(harness.state().main.data.feed_pump_state);

        // First Switch ON is the stopped gas pump; second is the stopped circulation pump.
        let switch_on: Vec<_> = harness.get_all_by_label("Switch ON").collect();
        assert_eq!(switch_on.len(), 2);
        switch_on[0].click();
        harness.run();
        settle(&mut harness);
        assert!(
            harness.state().message.is_none(),
            "control unexpectedly failed"
        );

        // Both write-one/write-zero requests completed, leaving their pulse bits low.
        assert!(!memory.read_bit(s7comm::Area::DataBlock(1), 100, 4).unwrap());
        assert!(!memory.read_bit(s7comm::Area::DataBlock(1), 100, 5).unwrap());

        harness.state_mut().prompt_outlet_valve_toggle();
        harness.run();
        settle(&mut harness);
        assert_eq!(
            harness.state().message.as_ref().unwrap().title,
            "open outlet valve"
        );
        // No state-changing command is sent until OK confirms the valve action.
        harness
            .get_by_role_and_label(AccessRole::Button, "OK")
            .click();
        harness.run();
        settle(&mut harness);
        assert!(harness.state().message.is_none());
        assert!(!memory.read_bit(s7comm::Area::DataBlock(1), 101, 0).unwrap());
        assert!(!memory.read_bit(s7comm::Area::DataBlock(1), 101, 1).unwrap());

        harness
            .get_by_role_and_label(AccessRole::Button, "System Stop")
            .click();
        harness.run();
        settle(&mut harness);
        assert!(!harness.state().main.plc_session_open);
        assert!(!harness.state().main.timer_running);
        assert_eq!(harness.state().main.data, PlcData::default());

        // After Stop, a control click must fail without crashing or changing the view.
        let switch_on: Vec<_> = harness.get_all_by_label("Switch ON").collect();
        switch_on[0].click();
        harness.run();
        settle(&mut harness);
        assert_eq!(
            harness.state().message.as_ref().unwrap().text,
            "PLC Not Connected"
        );
    }

    #[test]
    fn header_navigation_remains_fully_visible_at_minimum_width() {
        let (_directory, _repository, mut harness) = fixture();
        login(&mut harness);
        harness.set_size(egui::vec2(1040.0, 720.0));
        harness.run();
        settle(&mut harness);

        for label in [
            "Parameter Setting",
            "History Query",
            "User Management",
            "Exit",
        ] {
            let node = harness.get_by_role_and_label(AccessRole::Button, label);
            let rect = node.rect();
            assert!(rect.width() > 20.0, "{label} was clipped: {rect:?}");
            assert!(
                rect.left() >= 0.0 && rect.right() <= 1040.0,
                "{label} escaped viewport: {rect:?}"
            );
        }
        for label in ["PLC Connection", "System Status"] {
            let node = harness.get_by_label(label);
            let rect = node.rect();
            assert!(rect.width() > 50.0, "{label} was clipped: {rect:?}");
            assert!(
                rect.left() >= 0.0 && rect.right() <= 1040.0,
                "{label} escaped viewport: {rect:?}"
            );
        }
    }
}
