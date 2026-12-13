use clap::{Parser, Subcommand};
use p9x_core::AppPaths;
use p9x_dance::{DancePreviewOptions, render_dance_preview_png};
use p9x_stealth::{
    GoogleFlowCliArgs, TikTokUploadOptions, TikTokUploaderCliArgs, TikTokVisibility,
    WarmupCliArgs, WarmupConfig, YouTubePrivacy, YouTubeUploadOptions, YouTubeUploaderCliArgs,
    check_upload_session, check_youtube_session, create_safe_anchor, download_batch,
    download_latest, generate_clips, inspect_studio_posts, probe_flow, run_warmup,
    upload_video_to_tiktok, upload_video_to_youtube,
};
use p9x_tiktok::{DaemonSessionParams, TikTokManager};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "projecto-9x", version, about = "Projecto 9x Rust Server & Native CLI")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Start the HTTP/SSE dashboard server (default when no subcommand is given)
    Serve {
        #[arg(long)]
        port: Option<u16>,
    },
    /// Native TikTok Live manager CLI (drop-in replacement for tiktok/tiktok_manager.py in p9x-vpnd)
    Tiktok {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Internal detached SEI proxy + heartbeat daemon spawned by `tiktok --create`
    #[command(hide = true, name = "tiktok-daemon")]
    TiktokDaemon {
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        cookies: Option<PathBuf>,
        #[arg(long, default_value = "")]
        room_id: String,
        #[arg(long, default_value = "")]
        stream_id: String,
        #[arg(long, default_value = "")]
        device_id: String,
        #[arg(long, default_value = "")]
        install_id: String,
        #[arg(long, default_value = "127.0.0.1")]
        listen_host: String,
        #[arg(long, default_value_t = 19350)]
        listen_port: u16,
        #[arg(long)]
        output_url: String,
        #[arg(long, default_value = "")]
        uid: String,
        #[arg(long, default_value_t = 1080)]
        width: u32,
        #[arg(long, default_value_t = 1920)]
        height: u32,
    },
    /// Native TikTok organic warmup CLI (drop-in replacement for tiktok/tiktok_warmup.py in p9x-vpnd)
    Warmup(WarmupCliArgs),
    /// Native TikTok video uploader CLI (replaces tiktok/tiktok_uploader.py)
    UploadTiktok(TikTokUploaderCliArgs),
    /// Native YouTube Studio CDP uploader CLI (replaces youtube_zendriver_uploader.py)
    UploadYoutube(YouTubeUploaderCliArgs),
    /// Native Google Flow Veo/Imagen CLI (replaces google_flow_generator.py)
    GoogleFlow(GoogleFlowCliArgs),
    /// Render a Dance Party preview PNG frame
    Dance {
        #[arg(long, default_value = "arena_royale")]
        style: String,
        #[arg(long, default_value = "es")]
        lang: String,
        #[arg(long)]
        preview_out: Option<PathBuf>,
    },
}

pub async fn run_subcommand(cmd: Commands) -> anyhow::Result<bool> {
    match cmd {
        Commands::Serve { .. } => Ok(false),
        Commands::Tiktok { args } => {
            // p9x-vpnd invokes this spelling for an upload inside its namespace.
            if args.first().is_some_and(|arg| arg == "--upload-video") {
                let options = parse_vpn_upload_args(&args[1..])?;
                let result = upload_video_to_tiktok(&options).await;
                println!("{}", serde_json::to_string(&result)?);
                return Ok(true);
            }
            if matches!(args.first().map(String::as_str), Some("--check-upload-session" | "--inspect-studio-posts")) {
                let value = |flag: &str| args.windows(2).find(|pair| pair[0] == flag).map(|pair| pair[1].as_str());
                let cookies = value("--cookies").ok_or_else(|| anyhow::anyhow!("Falta --cookies."))?;
                let handle = value("--handle").unwrap_or_default();
                let response = if args[0] == "--check-upload-session" {
                    serde_json::to_value(check_upload_session(std::path::Path::new(cookies), handle, None).await)?
                } else {
                    serde_json::to_value(inspect_studio_posts(std::path::Path::new(cookies), handle).await)?
                };
                println!("{}", serde_json::to_string(&response)?);
                return Ok(true);
            }
            let paths = AppPaths::from_env();
            let mgr = TikTokManager::new(paths).with_daemonize(true);
            match mgr.run_cli_args(&args).await {
                Ok(val) => {
                    println!("{}", serde_json::to_string(&val)?);
                    Ok(true)
                }
                Err(e) => {
                    println!("{}", serde_json::json!({ "ok": false, "error": e }));
                    std::process::exit(1);
                }
            }
        }
        Commands::TiktokDaemon {
            session_id,
            cookies,
            room_id,
            stream_id,
            device_id,
            install_id,
            listen_host,
            listen_port,
            output_url,
            uid,
            width,
            height,
        } => {
            let paths = AppPaths::from_env();
            let mgr = TikTokManager::new(paths);
            if let Err(e) = mgr
                .run_daemon_session(DaemonSessionParams {
                    session_id,
                    cookies_path: cookies,
                    room_id,
                    stream_id,
                    device_id,
                    install_id,
                    listen_host,
                    listen_port,
                    output_url,
                    uid,
                    width,
                    height,
                })
                .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
            Ok(true)
        }
        Commands::Warmup(args) => {
            let mut cfg = WarmupConfig::from(args);
            // p9x-vpnd launches this entry point inside the VPN namespace.
            cfg.require_vpn = true;
            let res = run_warmup(cfg).await;
            println!("{}", serde_json::to_string(&res)?);
            Ok(true)
        }
        Commands::UploadTiktok(args) => {
            if args.check {
                let res = check_upload_session(&args.cookies, &args.handle, None).await;
                println!("{}", serde_json::to_string(&res)?);
            } else if args.inspect {
                let res = inspect_studio_posts(&args.cookies, &args.handle).await;
                println!("{}", serde_json::to_string(&res)?);
            } else {
                let visibility = match args.visibility.to_ascii_lowercase().as_str() {
                    "friends" => TikTokVisibility::Friends,
                    "private" => TikTokVisibility::Private,
                    _ => TikTokVisibility::Public,
                };
                let opts = TikTokUploadOptions {
                    cookies_path: args.cookies,
                    handle: args.handle,
                    video_path: PathBuf::from(args.video),
                    caption: args.caption,
                    visibility,
                    allow_comments: true,
                    allow_duet: true,
                    allow_stitch: true,
                    playlist: args.playlist,
                    schedule_time: None,
                    dry_run: args.dry_run,
                    logs_dir: None,
                };
                let res = upload_video_to_tiktok(&opts).await;
                println!("{}", serde_json::to_string(&res)?);
            }
            Ok(true)
        }
        Commands::UploadYoutube(args) => {
            if args.check {
                let res = check_youtube_session(&args.cookies).await;
                println!("{}", serde_json::to_string(&res)?);
            } else {
                let privacy = match args.privacy.to_ascii_lowercase().as_str() {
                    "unlisted" => YouTubePrivacy::Unlisted,
                    "private" => YouTubePrivacy::Private,
                    _ => YouTubePrivacy::Public,
                };
                let tags = args
                    .tags
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                let opts = YouTubeUploadOptions {
                    cookies_path: args.cookies,
                    video_path: PathBuf::from(args.video),
                    title: args.title,
                    description: args.description,
                    privacy,
                    tags,
                    made_for_kids: args.made_for_kids,
                };
                let res = upload_video_to_youtube(&opts).await;
                println!("{}", serde_json::to_string(&res)?);
            }
            Ok(true)
        }
        Commands::GoogleFlow(args) => {
            if args.probe {
                let shot = args.out_dir.join("probe.png");
                let res = probe_flow(&args.cookies, &args.url, &shot).await?;
                println!("{}", serde_json::to_string(&res)?);
            } else if args.create_safe_anchor {
                let path = create_safe_anchor(&args).await?;
                println!("{}", serde_json::json!({ "ok": true, "path": path }));
            } else if !args.download_latest.is_empty() {
                let path = download_latest(&args, &args.download_latest).await?;
                println!("{}", serde_json::json!({ "ok": true, "path": path }));
            } else if !args.download_batch.is_empty() {
                let names: Vec<String> = args
                    .download_batch
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                let paths = download_batch(&args, &names).await?;
                println!("{}", serde_json::json!({ "ok": true, "paths": paths }));
            } else {
                let res = generate_clips(&args).await?;
                println!("{}", serde_json::to_string(&res)?);
            }
            Ok(true)
        }
        Commands::Dance {
            style,
            lang,
            preview_out,
        } => {
            let png = render_dance_preview_png(&DancePreviewOptions {
                style,
                lang,
                ..Default::default()
            })?;
            if let Some(out) = preview_out {
                std::fs::write(&out, &png)?;
                println!("{}", serde_json::json!({ "ok": true, "out": out, "bytes": png.len() }));
            } else {
                println!("{}", serde_json::json!({ "ok": true, "bytes": png.len() }));
            }
            Ok(true)
        }
    }
}


fn parse_vpn_upload_args(args: &[String]) -> anyhow::Result<TikTokUploadOptions> {
    let allowed = ["--cookies", "--handle", "--video", "--caption-file", "--visibility", "--dry-run",
        "--allow-comments", "--allow-duet", "--allow-stitch"];
    let mut values = std::collections::HashMap::new();
    let (pairs, remainder) = args.as_chunks::<2>();
    for pair in pairs {
        anyhow::ensure!(allowed.contains(&pair[0].as_str()) &&
            values.insert(pair[0].as_str(), pair[1].as_str()).is_none(),
            "Argumento de subida inválido o duplicado.");
    }
    anyhow::ensure!(remainder.is_empty(), "Falta un valor de subida.");
    let required = |key| values.get(key).copied().ok_or_else(|| anyhow::anyhow!("Falta {key}"));
    let flag = |key: &str, default| match values.get(key).copied() {
        Some("1" | "true") => Ok(true),
        Some("0" | "false") => Ok(false),
        None => Ok(default),
        _ => Err(anyhow::anyhow!("Indicador de subida inválido.")),
    };
    Ok(TikTokUploadOptions {
        cookies_path: PathBuf::from(required("--cookies")?),
        handle: values.get("--handle").copied().unwrap_or_default().into(),
        video_path: PathBuf::from(required("--video")?),
        caption: std::fs::read_to_string(required("--caption-file")?)?,
        visibility: TikTokVisibility::parse(required("--visibility")?)?,
        allow_comments: flag("--allow-comments", true)?,
        allow_duet: flag("--allow-duet", true)?,
        allow_stitch: flag("--allow-stitch", true)?,
        playlist: String::new(),
        schedule_time: None,
        dry_run: flag("--dry-run", true)?,
        logs_dir: None,
    })
}
