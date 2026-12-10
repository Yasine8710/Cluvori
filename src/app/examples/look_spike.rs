//! Issue #15: measures look mode with the owner's own key before its defaults are final.
//!
//! cargo run --release -p cluvori --example look_spike -- <folder> [model]
//!
//! Uses the key saved in Cluvori (Credential Manager), up to 48 pictures from <folder>, batches of
//! 4, 8 and 16 at LOW and MEDIUM resolution, one request every 12 s. Prints tokens per picture and
//! time per request, and writes the captions to results/look_spike.csv (local, gitignored) so the
//! owner can judge them. Sends thumbnails and ids only, like the app.

use cluvori_ai::describe::describe_at;
use cluvori_ai::{default_model, Client};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().map(PathBuf::from) else {
        eprintln!("usage: look_spike <folder> [model]");
        std::process::exit(2);
    };
    let Some(key) = cluvori_win::keys::read_key() else {
        eprintln!("No key: add one in Cluvori > Settings > Describing first.");
        std::process::exit(2);
    };
    let client = match Client::new(&key, Duration::from_secs(120)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e.message());
            std::process::exit(1);
        }
    };
    let models = client.check_key().unwrap_or_default();
    println!("models: {}", models.join(", "));
    let model = args
        .next()
        .or_else(|| default_model(&models))
        .unwrap_or_default();
    println!("model: {model}");
    let mut pics: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    pics.retain(|p| {
        p.extension()
            .map(|e| {
                matches!(
                    e.to_string_lossy().to_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "heic" | "webp"
                )
            })
            .unwrap_or(false)
    });
    pics.truncate(48);
    let thumbs: Vec<(PathBuf, Vec<u8>)> = pics
        .iter()
        .filter_map(|p| cluvori_win::thumb::jpeg(p).map(|j| (p.clone(), j)))
        .collect();
    println!("pictures with thumbnails: {}", thumbs.len());
    let out_dir = PathBuf::from("../results");
    let _ = std::fs::create_dir_all(&out_dir);
    let mut csv = std::fs::File::create(out_dir.join("look_spike.csv")).expect("csv");
    let _ = writeln!(csv, "resolution,batch,file,caption,tags,text_in_image");
    let mut last = Instant::now() - Duration::from_secs(12);
    for res in ["MEDIA_RESOLUTION_LOW", "MEDIA_RESOLUTION_MEDIUM"] {
        for batch in [4usize, 8, 16] {
            let (mut reqs, mut tokens, mut pics_done, mut ms, mut failed) =
                (0, 0i64, 0usize, 0u128, 0);
            for chunk in thumbs.chunks(batch).take((16 / batch).max(1)) {
                std::thread::sleep(Duration::from_secs(12).saturating_sub(last.elapsed()));
                let imgs: Vec<(String, Vec<u8>)> = chunk
                    .iter()
                    .enumerate()
                    .map(|(i, (_, j))| (format!("a{}", i + 1), j.clone()))
                    .collect();
                let t = Instant::now();
                let r = describe_at(&client, &model, &imgs, res);
                last = Instant::now();
                ms += t.elapsed().as_millis();
                reqs += 1;
                match r {
                    Ok((looks, used)) => {
                        tokens += used;
                        pics_done += looks.len();
                        for l in looks {
                            let i: usize = l.id.trim_start_matches('a').parse().unwrap_or(1);
                            let name = chunk
                                .get(i - 1)
                                .and_then(|(p, _)| p.file_name())
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let q = |s: &str| s.replace('"', "'");
                            let _ = writeln!(
                                csv,
                                "{res},{batch},\"{}\",\"{}\",\"{}\",\"{}\"",
                                q(&name),
                                q(&l.caption),
                                q(&l.tags.join(" ")),
                                q(&l.text_in_image)
                            );
                        }
                    }
                    Err(e) => {
                        failed += 1;
                        println!("  {res} batch {batch}: {}", e.message());
                        if matches!(e, cluvori_ai::AiError::Quota { .. }) {
                            println!("stopped at the limit after these requests; rerun tomorrow for the rest");
                            return;
                        }
                    }
                }
            }
            println!(
                "{res:<24} batch {batch:>2}: {reqs} requests, {pics_done} described, {} tokens/picture, {} ms/request, {failed} failed",
                tokens / pics_done.max(1) as i64,
                ms / reqs.max(1) as u128
            );
        }
    }
    println!("captions: results/look_spike.csv");
}
