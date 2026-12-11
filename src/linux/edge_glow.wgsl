// Labs › Edge glow: a soft light along the inside of the focused window's
// bottom edge that swells and ripples with the voice, climbs a little way up
// the two sides, and turns to a sweeping shimmer while the dictation is
// transcribed. One full-screen triangle per frame over a transparent,
// click-through overlay; everything outside the window's rounded rect is
// left clear.

struct GlowUniforms {
    // The window's rect in target pixels: x, y, width, height.
    rect: vec4<f32>,
    // Corner radius (px), time (s), opacity (0..1), pixels per point.
    misc: vec4<f32>,
    // Smoothed voice level (0..1), processing mix (0..1), unused, unused.
    voice: vec4<f32>,
    // The theme's border colour (display values) and its strongest alpha.
    border: vec4<f32>,
    // The near-white highlight a loud voice lifts the edge toward.
    highlight: vec4<f32>,
    // The last eight voice levels, newest first: the center shows the newest,
    // the corners the oldest, so each syllable spreads outward.
    ripples: array<vec4<f32>, 2>,
};

@group(0) @binding(0) var<uniform> u: GlowUniforms;

// 1.0 when the target stores linear values (an sRGB texture) and the colours,
// which are display values, must be decoded first.
override linear_target: f32 = 0.0;

const TAU: f32 = 6.2831853;

@vertex
fn glow_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn ripple(i: i32) -> f32 {
    let v = u.ripples[i / 4];
    let k = i % 4;
    if k == 0 { return v.x; }
    if k == 1 { return v.y; }
    if k == 2 { return v.z; }
    return v.w;
}

// The level at `spread` (0 at the window's center, 1 at its sides).
fn ripple_at(spread: f32) -> f32 {
    let f = clamp(spread, 0.0, 1.0) * 7.0;
    let i = i32(floor(f));
    let j = min(i + 1, 7);
    return mix(ripple(i), ripple(j), fract(f));
}

// The band's height in points at `x` (0..1 across the window): a slow
// surface of two to three crests that drift sideways, swelling where the
// voice has rippled out to.
fn band(x: f32, t: f32, level: f32) -> f32 {
    let wave = 0.55 * sin(TAU * (x * 2.1) + t * 0.9)
        + 0.30 * sin(TAU * (x * 3.4) - t * 1.35 + 1.7)
        + 0.15 * sin(TAU * (x * 5.7) + t * 2.1 + 0.4);
    let here = mix(level, ripple_at(abs(x - 0.5) * 2.0), 0.7);
    return 14.0 + 7.0 * wave + here * (72.0 + 30.0 * wave);
}

fn rounded_box(q: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let d = abs(q) - (half - vec2<f32>(radius));
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - radius;
}

fn decode(c: vec3<f32>) -> vec3<f32> {
    if linear_target < 0.5 {
        return c;
    }
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn glow_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = u.rect.zw;
    if size.x < 2.0 || size.y < 2.0 || u.misc.z <= 0.0 {
        discard;
    }
    let p = position.xy - u.rect.xy;
    let radius = min(u.misc.x, 0.5 * min(size.x, size.y));
    let sdf = rounded_box(p - 0.5 * size, 0.5 * size, radius);
    if sdf > 0.5 {
        discard;
    }
    // Antialias the window's own rounded edge.
    let inside = clamp(0.5 - sdf, 0.0, 1.0);

    let s = u.misc.w;
    let t = u.misc.y;
    let level = u.voice.x;
    let processing = u.voice.y;

    // Distance up from the bottom edge, and in from the nearer side; inside
    // a bottom corner both follow the rounded edge instead.
    var up = size.y - p.y;
    var side = min(p.x, size.x - p.x);
    if up < radius && side < radius {
        let along = max(-sdf, 0.0);
        up = along;
        side = along;
    }

    let x = p.x / size.x;
    // Processing: a gentle breath and a bright crest that sweeps across.
    let sweep = exp(-pow((x - fract(t * 0.42)) * 7.0, 2.0)) * processing;
    let breath = 1.0 + 0.18 * sin(t * 3.2) * processing;

    let height = s * breath * (band(x, t, level) + 22.0 * sweep);
    let bottom = pow(clamp(1.0 - up / max(height, 1.0), 0.0, 1.0), 1.6);

    // Up each side the band itself climbs: at the corner exactly as thick as
    // the band there, waving and swelling with it, then thinning smoothly
    // out by about a sixth of the window's height.
    let edge = select(1.0, 0.0, p.x < 0.5 * size.x);
    let thick = s * breath * band(edge, t, level);
    let reach = 0.05 * size.y * (1.0 + 0.4 * mix(level, ripple_at(1.0), 0.5));
    let width = thick * exp(-up / max(reach, 1.0));
    // The band and its sides as one surface: a smooth union of how far each
    // has faded, so the crest curves up into each side without a seam.
    let b = up / max(height, 1.0);
    let r = side / max(width, 0.5);
    let k = 0.45;
    let h = clamp(0.5 + 0.5 * (r - b) / k, 0.0, 1.0);
    let joined = mix(r, b, h) - k * h * (1.0 - h);
    let intensity = pow(clamp(1.0 - joined, 0.0, 1.0), 1.6);
    if intensity <= 0.002 {
        discard;
    }
    // Loud speech and the processing crest lift the very edge toward white.
    let lift = clamp(level * 0.9 + sweep * 0.6, 0.0, 1.0) * exp(-up / (6.0 * s));
    let colour = mix(u.border.rgb, u.highlight.rgb, lift * 0.7);
    let alpha = intensity * u.border.a * u.misc.z * inside;
    return vec4<f32>(decode(colour) * alpha, alpha);
}
