use gpui::{div, prelude::*, px, rgb, Context, FontWeight, SharedString};
use gph_core::{parse_hex_color, ThemeConfig, ThemeMode};

use crate::app::{FocusArea, GrapheneApp};
use crate::theme::{ColorToken, Palette};
use crate::widgets::action_btn;

impl GrapheneApp {
    pub(crate) fn render_settings_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let active_pal = self.theme_config.active_palette();
        let presets = ThemeConfig::list_all_presets(self.vault.root());
        let mode_label = match self.theme_config.mode {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        let line_height = self.theme_config.typography.line_height;
        let border_radius = self.theme_config.typography.border_radius;
        let preset_focused = self.focus_area == FocusArea::SettingsPresetName;

        // Outer overlay container: backdrop is a SIBLING behind the modal card
        // so clicking inside the card can never bubble to close the modal.
        div()
            .id("settings-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("settings-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x000000aa))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings = false;
                        this.focus_area = FocusArea::Editor;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("settings-modal-card")
                    .relative()
                    .w(px(640.))
                    .max_h(px(660.))
                    .rounded(px(border_radius))
                    .bg(rgb(pal.bg_elev))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Header
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(pal.text))
                                            .child("Appearance & Theme Settings"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child("Stored at .gph/theme.toml · Custom presets in .gph/themes/"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("settings-close")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .text_color(rgb(pal.muted))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(pal.bg_hover)).text_color(rgb(pal.text)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_settings = false;
                                        this.focus_area = FocusArea::Editor;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    // Body
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p_5()
                            .flex()
                            .flex_col()
                            .gap_4()
                            // Presets + Save as New Preset
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("PRESETS"),
                                    )
                                    .child(
                                        div().flex().flex_wrap().gap_2().children(
                                            presets.into_iter().enumerate().map(|(i, p)| {
                                                let slug = self
                                                    .theme_config
                                                    .name
                                                    .to_lowercase()
                                                    .replace(' ', "-");
                                                let active = slug == p.to_lowercase()
                                                    || self
                                                        .theme_config
                                                        .name
                                                        .to_lowercase()
                                                        .contains(&p.to_lowercase());
                                                let load_name = p.clone();
                                                div()
                                                    .id(("st-preset", i))
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_full()
                                                    .text_xs()
                                                    .bg(rgb(if active {
                                                        pal.bg_active
                                                    } else {
                                                        pal.bg
                                                    }))
                                                    .border_1()
                                                    .border_color(rgb(if active {
                                                        pal.accent
                                                    } else {
                                                        pal.border
                                                    }))
                                                    .text_color(rgb(if active {
                                                        pal.accent_bright
                                                    } else {
                                                        pal.text
                                                    }))
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(rgb(pal.accent)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.apply_theme_preset(&load_name);
                                                        cx.notify();
                                                    }))
                                                    .child(SharedString::from(p))
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_2()
                                            .mt_1()
                                            .child(
                                                div()
                                                    .id("st-new-preset-input")
                                                    .flex_1()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(pal.bg))
                                                    .border_1()
                                                    .border_color(rgb(if preset_focused {
                                                        pal.accent
                                                    } else {
                                                        pal.border
                                                    }))
                                                    .text_xs()
                                                    .text_color(rgb(if self
                                                        .new_preset_name
                                                        .is_empty()
                                                    {
                                                        pal.muted
                                                    } else {
                                                        pal.text
                                                    }))
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.focus_area =
                                                            FocusArea::SettingsPresetName;
                                                        cx.notify();
                                                    }))
                                                    .child(SharedString::from(if self
                                                        .new_preset_name
                                                        .is_empty()
                                                    {
                                                        "New preset name (click to type)..."
                                                            .to_string()
                                                    } else {
                                                        self.new_preset_name.clone()
                                                    })),
                                            )
                                            .child(action_btn("st-save-preset", "Save as Preset").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_new_preset();
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            )
                            // Mode
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("MODE"),
                                    )
                                    .child(
                                        div().flex().gap_2().children(
                                            [("dark", ThemeMode::Dark), ("light", ThemeMode::Light)]
                                                .into_iter()
                                                .enumerate()
                                                .map(|(i, (lbl, m))| {
                                                    let active = self.theme_config.mode == m;
                                                    div()
                                                        .id(("st-mode", i))
                                                        .px_3()
                                                        .py_1()
                                                        .rounded_md()
                                                        .text_xs()
                                                        .bg(rgb(if active {
                                                            pal.bg_active
                                                        } else {
                                                            pal.bg
                                                        }))
                                                        .border_1()
                                                        .border_color(rgb(if active {
                                                            pal.accent
                                                        } else {
                                                            pal.border
                                                        }))
                                                        .text_color(rgb(if active {
                                                            pal.accent_bright
                                                        } else {
                                                            pal.text
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.theme_config.mode = m;
                                                            this.dark_mode = m == ThemeMode::Dark;
                                                            cx.notify();
                                                        }))
                                                        .child(lbl)
                                                }),
                                        ),
                                    ),
                            )
                            // Color tokens (3x3 grid matching gph-gui)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(format!(
                                                "COLORS ({mode_label}) — click any hex field to edit live"
                                            ))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_2()
                                            .children(ColorToken::ALL.into_iter().enumerate().map(
                                                |(i, token)| {
                                                    let focused = self.focus_area
                                                        == FocusArea::SettingsColor(token);
                                                    let hex_str = token.get(active_pal).to_string();
                                                    let swatch = parse_hex_color(&hex_str)
                                                        .unwrap_or(pal.border);
                                                    let click_val = hex_str.clone();
                                                    div()
                                                        .id(("st-col", i))
                                                        .w(px(180.))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(rgb(pal.muted))
                                                                .child(token.label()),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("st-col-input", i))
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap_2()
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_md()
                                                                .bg(rgb(pal.bg))
                                                                .border_1()
                                                                .border_color(rgb(if focused {
                                                                    pal.accent
                                                                } else {
                                                                    pal.border
                                                                }))
                                                                .cursor_text()
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.focus_area =
                                                                            FocusArea::SettingsColor(token);
                                                                        this.settings_color_input =
                                                                            click_val.clone();
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    div()
                                                                        .w(px(18.))
                                                                        .h(px(18.))
                                                                        .rounded_sm()
                                                                        .bg(rgb(swatch))
                                                                        .border_1()
                                                                        .border_color(rgb(pal.border)),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_family("Menlo")
                                                                        .text_xs()
                                                                        .text_color(rgb(pal.text))
                                                                        .child(SharedString::from(
                                                                            hex_str,
                                                                        )),
                                                                ),
                                                        )
                                                },
                                            )),
                                    ),
                            )
                            // Typography & Geometry
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("TYPOGRAPHY & GEOMETRY"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_4()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Font: {:.0}px",
                                                                self.font_size
                                                            ))),
                                                    )
                                                    .child(action_btn("st-fdec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.font_size =
                                                                (this.font_size - 1.0).max(11.0);
                                                            this.theme_config.typography.font_size =
                                                                this.font_size;
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-finc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.font_size =
                                                                (this.font_size + 1.0).min(24.0);
                                                            this.theme_config.typography.font_size =
                                                                this.font_size;
                                                            cx.notify();
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Line height: {line_height:.2}"
                                                            ))),
                                                    )
                                                    .child(action_btn("st-ldec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .line_height =
                                                                (this.theme_config
                                                                    .typography
                                                                    .line_height
                                                                    - 0.05)
                                                                    .max(1.2);
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-linc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .line_height =
                                                                (this.theme_config
                                                                    .typography
                                                                    .line_height
                                                                    + 0.05)
                                                                    .min(2.2);
                                                            cx.notify();
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Radius: {border_radius:.0}px"
                                                            ))),
                                                    )
                                                    .child(action_btn("st-rdec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .border_radius =
                                                                (this.theme_config
                                                                    .typography
                                                                    .border_radius
                                                                    - 1.0)
                                                                    .max(0.0);
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-rinc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .border_radius =
                                                                (this.theme_config
                                                                    .typography
                                                                    .border_radius
                                                                    + 1.0)
                                                                    .min(18.0);
                                                            cx.notify();
                                                        }),
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div().flex().flex_wrap().gap_2().items_center().child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child("Mono font:"),
                                        )
                                        .children(
                                            ["Menlo", "SF Mono", "JetBrains Mono", "Courier"]
                                                .into_iter()
                                                .enumerate()
                                                .map(|(i, f)| {
                                                    let active = self
                                                        .theme_config
                                                        .typography
                                                        .font_mono
                                                        .contains(f);
                                                    let font_name = f;
                                                    div()
                                                        .id(("st-font", i))
                                                        .px_2()
                                                        .py_0p5()
                                                        .rounded_md()
                                                        .text_xs()
                                                        .bg(rgb(if active {
                                                            pal.bg_active
                                                        } else {
                                                            pal.bg
                                                        }))
                                                        .border_1()
                                                        .border_color(rgb(if active {
                                                            pal.accent
                                                        } else {
                                                            pal.border
                                                        }))
                                                        .text_color(rgb(if active {
                                                            pal.accent_bright
                                                        } else {
                                                            pal.text
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.theme_config
                                                                    .typography
                                                                    .font_mono =
                                                                    font_name.to_string();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(font_name)
                                                }),
                                        ),
                                    ),
                            )
                            // AI Provider section (global ~/.config/gph/config.toml)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .pt_3()
                                    .border_t_1()
                                    .border_color(rgb(pal.border))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("AI PROVIDER (OPT-IN)"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .children(
                                                [
                                                    gph_core::ai::AiProviderKind::None,
                                                    gph_core::ai::AiProviderKind::Gemini,
                                                    gph_core::ai::AiProviderKind::Ollama,
                                                ]
                                                .into_iter()
                                                .enumerate()
                                                .map(|(idx, kind)| {
                                                    let active =
                                                        self.ai_config.default_provider == kind;
                                                    div()
                                                        .id(("st-ai-prov", idx))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded_md()
                                                        .bg(rgb(if active {
                                                            pal.accent
                                                        } else {
                                                            pal.bg_hover
                                                        }))
                                                        .text_xs()
                                                        .text_color(rgb(if active {
                                                            0xffffff
                                                        } else {
                                                            pal.text
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.ai_config.default_provider =
                                                                    kind;
                                                                let _ =
                                                                    this.ai_config.save_global();
                                                                this.status = format!(
                                                                    "AI provider set to {}",
                                                                    kind.label()
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(kind.label())
                                                }),
                                            ),
                                    )
                                    .child({
                                        let st = self.ai_config.status();
                                        let key_label = if st.gemini_key_present {
                                            "Gemini key: configured"
                                        } else {
                                            "Gemini key: missing (GEMINI_API_KEY / keychain)"
                                        };
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(format!(
                                                "{key_label}  ·  Ollama: {}",
                                                st.ollama_base_url
                                            )))
                                            .child(action_btn("st-ai-clear-cache", "Clear Cache").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    let p = this
                                                        .vault
                                                        .meta_dir()
                                                        .join("ai_cache.db");
                                                    if p.exists() {
                                                        if let Ok(cache) =
                                                            gph_core::ai::AiCache::open(&p)
                                                        {
                                                            let _ = cache.clear();
                                                        }
                                                    }
                                                    this.status = "Cleared AI cache".to_string();
                                                    cx.notify();
                                                }),
                                            ))
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child("Web grounding & save-time flagging")
                                            .child(
                                                action_btn(
                                                    "st-ai-grounding",
                                                    if self.ai_config.grounding_default {
                                                        "Grounding: ON"
                                                    } else {
                                                        "Grounding: OFF"
                                                    },
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.ai_config.grounding_default =
                                                        !this.ai_config.grounding_default;
                                                    let _ = this.ai_config.save_global();
                                                    this.ai_verify_on_save =
                                                        this.ai_config.grounding_default;
                                                    cx.notify();
                                                })),
                                            ),
                                    ),
                            ),
                    )
                    // Footer
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .bg(rgb(pal.ribbon_bg))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(action_btn("st-reset", "Reset Default").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.apply_theme_preset("obsidian");
                                    cx.notify();
                                },
                            )))
                            .child(
                                div()
                                    .id("st-save")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(pal.accent))
                                    .text_color(rgb(0xffffff))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_current_theme();
                                        this.show_settings = false;
                                        this.focus_area = FocusArea::Editor;
                                        cx.notify();
                                    }))
                                    .child("Save to .gph/theme.toml"),
                            ),
                    ),
            )
    }
}
