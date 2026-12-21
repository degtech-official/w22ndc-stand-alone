//! Offline texture packing for the plateau material. All inputs are 2k.
//! No channels encode the map, visibility, game state, or geometry.
//! Reads the CC0 textures Dirt Aerial 03 and Rocks Ground 02 by Rob Tuytel.
//! https://polyhaven.com/a/dirt_aerial_03
//! https://polyhaven.com/a/rocks_ground_02
use anyhow::{Context, Result, bail, ensure};
use image::RgbImage;
use std::io::{BufWriter, Write};
use std::path::Path;

const W: usize = 1024;
type Pixel = [u8; 4];

fn load(root: &Path, name: &str) -> Result<RgbImage> {
    let path = root.join(format!("{name}_2k.jpg"));
    let image = image::open(&path)
        .with_context(|| path.display().to_string())?
        .into_rgb8();
    ensure!(
        image.dimensions() == (W as u32 * 2, W as u32 * 2),
        "{} must be 2048 × 2048",
        path.display()
    );
    Ok(image)
}

fn collect(root: &Path, name: &str, map: &str, measure: impl Fn([f32; 3]) -> f32) -> Result<Vec<f32>> {
    let im = load(root, &format!("{name}_{map}"))?;
    let mut out = vec![0.; W * W];
    for (x, y, p) in im.enumerate_pixels() {
        out[(x / 2) as usize + (y / 2) as usize * W] += measure(p.0.map(|v| v as f32)) * 0.25;
    }
    Ok(out)
}

fn aggregate(root: &Path, name: &str, occlusion: f32, spread: f32) -> Result<Vec<u8>> {
    let ao = collect(root, name, "ao", |p| p[0])?;
    let raw = collect(
        root,
        name,
        if name == "rocks_ground_02" { "col" } else { "diff" },
        |p| p[0] * 0.234 + p[1] * 0.672 + p[2] * 0.094,
    )?;
    // Blend in log space to keep bright grains from bleaching the base.
    let mut light = Vec::with_capacity(W * W);
    for (y, o) in raw.iter().zip(&ao) {
        light.push((6. + *y).ln() + occlusion * (58. + *o).ln());
    }
    if name == "rocks_ground_02" {
        // Remove uneven illumination without removing a stone's contact
        // shadow. The broad illumination comes from the game scene.
        let mut detail = light.clone();
        let mut temp = vec![0.; W * W];
        let r = 43;
        for _ in 0..2 {
            for j in 0..W {
                let mut sum = (0..=2 * r).map(|k| detail[j * W + (k + W - r) % W]).sum::<f32>();
                for i in 0..W {
                    temp[i * W + j] = sum / (2 * r + 1) as f32;
                    sum += detail[j * W + (i + 1 + r) % W] - detail[j * W + (i + W - r) % W];
                }
            }
            std::mem::swap(&mut temp, &mut detail);
        }
        let shadow = collect(root, name, "nor_gl", |[r, g, b]| {
            let dot = (b - 127.5) * 0.84 - (r - 127.5) * 0.52 - (g - 127.5) * 0.34;
            (47. + dot.max(0.)).ln()
        })?;
        for i in 0..light.len() {
            light[i] = light[i] - 0.91 * detail[i] + 1.43 * shadow[i];
        }
    }
    let mean = light.iter().map(|x| *x as f64).sum::<f64>() / (light.len() as f64);
    let variance = light.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / (light.len() as f64);
    let rms = variance.sqrt() as f32;
    ensure!((0.02..1.).contains(&rms), "Unexpected variance for {name}");
    let bytes: Vec<_> = light
        .iter()
        .map(|y| {
            let v = (*y - mean as f32) / rms * spread;
            (127.5 + 127.5 * (v / 127.5).tanh()).round() as u8
        })
        .collect();
    let mut h = [0; 256];
    for &v in &bytes {
        h[v as usize] += 1
    }
    let mut s = 0;
    for v in &mut h {
        s += *v;
        *v = s
    }
    let quant = [1, 10, 50, 90, 99].map(|q| h.partition_point(|&n| n * 100 < W * W * q));
    println!("{name} rms {rms:.4} quantiles {quant:?}");
    Ok(bytes)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(folder), Some(output), None) = (args.next(), args.next(), args.next()) else {
        bail!("ground <directory of six 2K JPEG images> <new output.bin>");
    };
    let root = Path::new(&folder);
    let base = aggregate(root, "dirt_aerial_03", 0.45, 39.)?;
    let grain = aggregate(root, "rocks_ground_02", 0.73, 49.)?;
    let x = collect(root, "dirt_aerial_03", "nor_gl", |p| p[0] - 127.5)?;
    let z = collect(root, "dirt_aerial_03", "nor_gl", |p| 127.5 - p[1])?;
    let normal = |v: f32| (127.5 + v * 1.63).round().clamp(0., 255.) as u8;
    let mut pixels: Vec<Pixel> = (0..W * W)
        .map(|i| [base[i], normal(x[i]), normal(z[i]), grain[i]])
        .collect();
    let mut file = BufWriter::new(
        std::fs::File::create_new(&output).with_context(|| Path::new(&output).display().to_string())?,
    );
    let mut w = W;
    let mut expected = 0;
    loop {
        let buf = pixels[..w * w].as_flattened();
        expected += buf.len();
        file.write_all(buf)?;
        if w == 1 {
            break;
        }
        for y in 0..w / 2 {
            for x in 0..w / 2 {
                let p = 2 * (x + y * w);
                pixels[x + y * w / 2] = std::array::from_fn(|j| {
                    let sum = [p, p + 1, p + w, p + w + 1]
                        .iter()
                        .map(|&i| pixels[i][j] as u32)
                        .sum::<u32>();
                    ((sum + 2) / 4) as u8
                });
            }
        }
        w /= 2
    }
    file.flush()?;
    println!("{expected} bytes. Last mip {:?}", pixels[0]);
    assert_eq!(expected, 5592404);
    Ok(())
}
