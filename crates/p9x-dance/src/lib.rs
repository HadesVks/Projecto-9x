//! Real-time 2D/3D procedural RGBA frame renderer, War/Arena engine, GokuHost,
//! VTuberFlow, Roblox Gift Widget, and 44.1kHz Stereo SFX Synthesizer for Projecto 9x.

pub mod canvas;
pub mod goku_host;
pub mod roblox_widget;
pub mod vtuber_flow;
pub mod war_engine;
pub mod war_renderer_3d;
pub mod war_sfx;
pub mod worker;

pub use p9x_core;
pub use canvas::{Canvas, FRAME_H, FRAME_W, FontBank, Rgb, RgbaColor};
pub use goku_host::{GokuForm, GokuHostState, GokuPose, render_goku_frame};
pub use roblox_widget::{render_roblox_gift_widget, render_widget_image};
pub use vtuber_flow::{VtuberFlowState, VtuberStateKind, render_vtuber_frame, smoothstep_blend};
pub use war_engine::{
    DanceSignal, Team, UnitType, WarBattlefield3D, draw_war_hud_overlay, normalize_gift_hud_mode,
    normalize_gift_hud_pos, resolve_circle_aabb, sanitize_gift_labels,
};
pub use war_renderer_3d::{DrawInstance, InstanceKind, Mat4, Vec3, WarRenderer3D, project_world_to_screen, spinner_bowl_height};
pub use war_sfx::{
    SFX_NAMES, SfxMixer, SfxTimelineEvent, ensure_war_sfx_assets, list_sfx_variants,
    mix_sfx_timeline_to_wav, synthesize_sfx,
};
pub use worker::{
    DANCE_FRAME_BYTES, DANCE_H, DANCE_W, DanceConfig, DanceEvent, DancePreviewOptions, DanceStyle,
    DanceWorkerHandle, DanceWorldState, render_dance_preview_png, resolve_dance_style,
    spawn_dance_worker,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_resolve_dance_style_aliases() {
        assert_eq!(resolve_dance_style("war", DanceStyle::ClubPlaza), DanceStyle::FactionWar);
        assert_eq!(resolve_dance_style("team_battle", DanceStyle::ClubPlaza), DanceStyle::FactionWar);
        assert_eq!(resolve_dance_style("boss_raid", DanceStyle::ClubPlaza), DanceStyle::ArenaRoyale);
        assert_eq!(resolve_dance_style("vip_race", DanceStyle::ClubPlaza), DanceStyle::SpinnerClash);
        assert_eq!(resolve_dance_style("goku", DanceStyle::FactionWar), DanceStyle::GokuLive);
        assert_eq!(resolve_dance_style("flow", DanceStyle::FactionWar), DanceStyle::VtuberFlow);
        assert_eq!(resolve_dance_style("unknown_xyz", DanceStyle::KingDuel), DanceStyle::KingDuel);
    }

    #[test]
    fn test_war_engine_transitions_and_gift_tiers() {
        let mut war = WarBattlefield3D::new("es", "MEXICO", "COLOMBIA", false, 0.0);
        assert_eq!(war.team_a_name, "MEXICO");
        assert_eq!(war.team_b_name, "COLOMBIA");
        assert_eq!(war.alive_outpost_count(Team::Red), 2);
        assert!((war.get_base_shield_mult(Team::Red) - 0.75).abs() < 1e-5);

        // Chat team assignment
        let t = war.handle_chat("@carlos", "Vamos MEXICO!", 1.0);
        assert_eq!(t, Team::Red);
        assert!(!war.units.is_empty());

        // Gift tier 100+ -> Nuke + Coloso + Twin F-35
        let (gt, key, _) = war.handle_gift("@carlos", 100, "Hand Hearts", 2.0);
        assert_eq!(gt, Team::Red);
        assert_eq!(key, "hand_hearts");
        assert!(war.supreme_commander.is_some());
        assert!(war.airstrikes.len() >= 2);
        assert!(war.projectiles.iter().any(|p| p.kind == "nuke"));

        // Step until nuke impacts Blue base (bypasses shield -> -700 HP)
        let hp_before = war.base_b_hp;
        for step in 0..30 {
            war.step(0.05, 2.0 + (step as f64) * 0.05, false);
        }
        assert!(war.base_b_hp < hp_before);

        // Fatal base damage declares victory and increments wins
        war.damage_base(Team::Blue, 10_000.0, "@carlos", 5.0, true);
        assert!(war.victory.is_some());
        assert_eq!(war.team_a_wins, 1);

        // Advancing past victory banner resets round cleanly
        war.step(0.05, 10.0, false);
        assert!(war.victory.is_none());
        assert_eq!(war.round_num, 2);
        assert!((war.base_b_hp - war.base_max_hp).abs() < 1e-3);
    }

    #[test]
    fn test_goku_host_forms_and_render() {
        let mut goku = GokuHostState::new("es");
        assert_eq!(goku.form, GokuForm::Base);
        goku.handle_member("@juan", 1.0);
        assert_eq!(goku.greeted_total, 1);

        goku.handle_gift("@juan", "Hand Hearts", 100, 1, 2.0);
        assert_eq!(goku.form, GokuForm::Ui);
        assert_eq!(goku.pose, GokuPose::Genkidama);
        assert!(goku.power_level > 9001);

        goku.tick(2.5);
        let fonts = FontBank::load_system();
        let mut canvas = Canvas::new(FRAME_W, FRAME_H);
        render_goku_frame(&mut canvas, &goku, 2.5, &fonts);
        let rgba = canvas.to_rgba_bytes();
        assert_eq!(rgba.len(), DANCE_FRAME_BYTES);
        assert!(rgba.iter().any(|&b| b != 0));
    }

    #[test]
    fn test_vtuber_flow_state_machine_and_blend() {
        let tmp = std::env::temp_dir().join("p9x_vtuber_test_profiles");
        let mut vt = VtuberFlowState::new(tmp, "default", "es");
        assert_eq!(vt.active_state, VtuberStateKind::Idle);

        vt.handle_chat("@sofia", "Hola!", 1.0);
        assert_eq!(vt.active_state, VtuberStateKind::Listen);

        vt.handle_speech("@sofia", "¡Hola Sofia!", 3.5, "gift", 1.5);
        assert_eq!(vt.active_state, VtuberStateKind::Hype);
        assert!(vt.talking);

        let a = vec![0u8; 12];
        let b = vec![200u8; 12];
        let mid = smoothstep_blend(&a, &b, 5, 10);
        assert_eq!(mid.len(), 12);
        assert!(mid[0] > 40 && mid[0] < 160);
    }

    #[test]
    fn test_sfx_synthesis_and_pcm_mixing() {
        for &name in SFX_NAMES {
            let buf = synthesize_sfx(name).expect("known sfx cue must synthesize");
            assert!(buf.len() > 1000, "sfx {name} too short");
            assert!(buf.iter().any(|&s| s.abs() > 0.01), "sfx {name} is silent");
        }

        let mut mixer = SfxMixer::new_procedural();
        mixer.trigger("cannon", 0.9);
        mixer.trigger("laser", 0.7);
        assert_eq!(mixer.active_voices(), 2);

        let mut pcm = vec![0i16; 2048];
        mixer.mix_i16_stereo(&mut pcm);
        assert!(pcm.iter().any(|&s| s != 0), "mixed stereo PCM must be non-silent");

        // Offline WAV export roundtrip
        let tmp_dir = std::env::temp_dir().join("p9x_sfx_test");
        let out_wav = tmp_dir.join("mix_test.wav");
        let res = mix_sfx_timeline_to_wav(
            &tmp_dir,
            &[
                SfxTimelineEvent { time_sec: 0.0, name: "cannon".into(), gain: 0.8 },
                SfxTimelineEvent { time_sec: 0.15, name: "explosion".into(), gain: 0.9 },
            ],
            1.0,
            &out_wav,
        )
        .expect("mix_sfx_timeline_to_wav succeeds");
        assert!(res.metadata().expect("wav exists").len() > 44_000);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_roblox_widget_even_dimensions_and_pixels() {
        let fonts = FontBank::load_system();
        let assets_dir = std::path::Path::new("/home/hades/Proyectos/Projecto-9x/dance_party/assets/gifts");
        let img = render_widget_image(assets_dir, 720, &fonts);
        assert_eq!(img.width() % 2, 0);
        assert_eq!(img.height() % 2, 0);
        assert!(img.width() >= 120 && img.height() >= 150);
        assert!(img.as_raw().iter().any(|&b| b != 0));
    }

    #[test]
    fn test_command_json_parsing_and_preview_png() {
        let ev = DanceEvent::from_json_line(
            r#"{"type":"gift","user":"@king","giftName":"Doughnut","coins":30,"repeatCount":2}"#,
        )
        .expect("parse gift json");
        match ev {
            DanceEvent::Gift { user, coins, repeat_count, .. } => {
                assert_eq!(user, "@king");
                assert_eq!(coins, 30);
                assert_eq!(repeat_count, 2);
            }
            _ => panic!("expected Gift variant"),
        }

        let hud_ev = DanceEvent::from_json_line(
            r#"{"type":"hud","giftHudMode":"floating","giftHudPos":"top_left","giftHudTitle":"SUPPORT"}"#,
        )
        .expect("parse hud json");
        let mut state = DanceWorldState::new(&DanceConfig::default(), 0.0);
        state.apply_event(hud_ev, 0.1);
        assert_eq!(state.gift_hud_pos, "top_left");
        assert_eq!(state.gift_hud_title, "SUPPORT");

        // Render PNG preview across styles
        let png = render_dance_preview_png(&DancePreviewOptions {
            style: "faction_war".into(),
            lang: "es".into(),
            team_a: "RD".into(),
            team_b: "PR".into(),
            gift_hud_mode: "floating".into(),
            gift_hud_pos: "bottom_right".into(),
            gift_hud_title: "APOYO".into(),
            gift_labels: HashMap::new(),
            vtuber_profile: "default".into(),
        })
        .expect("render preview png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 8_000);
    }

    #[tokio::test]
    async fn test_spawn_dance_worker_pipes_rgba_frames() {
        let (client, mut server) = tokio::io::duplex(DANCE_FRAME_BYTES * 4);
        let (sig_tx, _sig_rx) = tokio::sync::mpsc::unbounded_channel();
        let cfg = DanceConfig {
            fps: 24,
            style: DanceStyle::FactionWar,
            ..Default::default()
        };
        let handle = spawn_dance_worker(cfg, client, Some(sig_tx));
        assert!(handle.send_event(DanceEvent::Viewers { count: 99 }));

        use tokio::io::AsyncReadExt;
        let mut frame = vec![0u8; DANCE_FRAME_BYTES];
        server.read_exact(&mut frame).await.expect("read full 720x1280 RGBA frame");
        assert!(frame.iter().any(|&b| b != 0));

        handle.stop();
        let count = handle.join_handle.await.expect("join").expect("worker ok");
        assert!(count >= 1);
    }
}
