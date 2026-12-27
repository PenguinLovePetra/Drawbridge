// Glass panes. This file is not part of the upstream crate. See glass.rs.
//
// Colors are premultiplied by alpha, which is below one where the window lets through what is
// behind it.

SamplerState s_picture: register(s0);
Texture2D<float4> t_soft: register(t4);
Texture2D<float4> t_clear: register(t5);

float2 corner_of(uint vertex_id) {
    return float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
}

float4 to_clip(float2 position, float2 size) {
    return float4(position / size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
}

/*
**              Blur
*/

cbuffer BlurParams: register(b2) {
    float4 blur_region;
    float4 blur_readable;
    float2 blur_target_size;
    float2 blur_source_size;
    float2 blur_direction;
    float blur_deviation;
    float blur_pad;
};

float4 read_source(float2 position) {
    float2 inside = clamp(position, blur_readable.xy, blur_readable.zw);
    return t_soft.SampleLevel(s_picture, inside / blur_source_size, 0.0);
}

float4 backdrop_down_vertex(uint vertex_id: SV_VertexID): SV_Position {
    return to_clip(lerp(blur_region.xy, blur_region.zw, corner_of(vertex_id)), blur_target_size);
}

// Halves the picture. The samples overlap, so that small bright details don't flicker as they
// move from one pixel to the next.
float4 backdrop_down_fragment(float4 position: SV_Position): SV_Target {
    float2 at = position.xy * 2.0;
    float4 sum = read_source(at + float2(-1.0, -1.0));
    sum += read_source(at + float2(1.0, -1.0));
    sum += read_source(at + float2(-1.0, 1.0));
    sum += read_source(at + float2(1.0, 1.0));
    return sum * 0.25;
}

float4 backdrop_blur_vertex(uint vertex_id: SV_VertexID): SV_Position {
    return backdrop_down_vertex(vertex_id);
}

float weight_at(float distance) {
    return exp(-0.5 * distance * distance / (blur_deviation * blur_deviation));
}

float4 backdrop_blur_fragment(float4 position: SV_Position): SV_Target {
    float4 sum = read_source(position.xy);
    float total = 1.0;
    [unroll]
    for (int i = 1; i < 14; i += 2) {
        // One sample between two pixels reads both of them.
        float near = weight_at(float(i));
        float far = weight_at(float(i + 1));
        float both = near + far;
        float2 offset = blur_direction * (float(i) + far / max(both, 1e-6));
        sum += (read_source(position.xy + offset) + read_source(position.xy - offset)) * both;
        total += both * 2.0;
    }
    return sum / total;
}

/*
**              Glass
*/

static const uint KIND_VEIL = 1u;
static const uint KIND_SHADOW = 2u;

cbuffer GlassParams: register(b2) {
    float4 glass_bounds;
    float4 glass_mask;
    float4 glass_readable;
    float2 glass_viewport;
    float2 glass_soft_size;
    float4 glass_clear_readable;
    float2 glass_clear_size;
    float glass_clear_scale;
    float glass_through;
    float2 glass_pointer;
    float glass_soft_scale;
    uint glass_kind;
    float glass_radius;
    float glass_bezel;
    float glass_brightest;
    float glass_presence;
    float glass_gray;
    float glass_cover;
    float glass_rim;
    float glass_elevation;
};

float4 glass_vertex(uint vertex_id: SV_VertexID): SV_Position {
    float reach = glass_elevation * 2.5;
    float2 low = max(glass_bounds.xy - reach, glass_mask.xy);
    float2 high = max(min(glass_bounds.zw + reach, glass_mask.zw), low);
    return to_clip(lerp(low, high, corner_of(vertex_id)), glass_viewport);
}

// Distance to a rounded rectangle around the origin, negative inside.
float rounded_distance(float2 at, float2 half_size, float radius) {
    float2 corner = abs(at) - half_size + radius;
    return length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
}

// The way out of the rounded rectangle.
float2 outward(float2 at, float2 half_size, float radius) {
    float2 corner = abs(at) - half_size + radius;
    float2 side = float2(at.x < 0.0 ? -1.0 : 1.0, at.y < 0.0 ? -1.0 : 1.0);
    float2 way = corner.x > corner.y ? float2(1.0, 0.0) : float2(0.0, 1.0);
    if (corner.x > 0.0 && corner.y > 0.0) {
        way = normalize(corner);
    }
    return way * side;
}

// A cubic filter in four samples. The blurred picture can be sixteen times smaller than the
// window, and a linear filter would show its pixels as diamonds.
float4 read_soft(float2 position) {
    float2 at = clamp(position * glass_soft_scale, glass_readable.xy, glass_readable.zw);
    float2 base = floor(at - 0.5) + 0.5;
    float2 f = at - base;
    float2 f2 = f * f;
    float2 f3 = f2 * f;
    float2 w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    float2 w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    float2 w3 = f3 / 6.0;
    float2 w2 = 1.0 - w0 - w1 - w3;
    float2 near_share = w0 + w1;
    float2 far_share = w2 + w3;
    float2 near = clamp(base - 1.0 + w1 / near_share, glass_readable.xy, glass_readable.zw);
    float2 far = clamp(base + 1.0 + w3 / far_share, glass_readable.xy, glass_readable.zw);
    near /= glass_soft_size;
    far /= glass_soft_size;
    float4 top = t_soft.SampleLevel(s_picture, near, 0.0) * near_share.x
        + t_soft.SampleLevel(s_picture, float2(far.x, near.y), 0.0) * far_share.x;
    float4 bottom = t_soft.SampleLevel(s_picture, float2(near.x, far.y), 0.0) * near_share.x
        + t_soft.SampleLevel(s_picture, far, 0.0) * far_share.x;
    return top * near_share.y + bottom * far_share.y;
}

float4 read_clear(float2 position) {
    float2 at = clamp(position * glass_clear_scale, glass_clear_readable.xy, glass_clear_readable.zw);
    return t_clear.SampleLevel(s_picture, at / glass_clear_size, 0.0);
}

float luminance(float3 color) {
    float3 low = color / 12.92;
    float3 high = pow(max((color + 0.055) / 1.055, 0.0), 2.4);
    float3 lit = float3(
        color.r <= 0.04045 ? low.r : high.r,
        color.g <= 0.04045 ? low.g : high.g,
        color.b <= 0.04045 ? low.b : high.b
    );
    return dot(lit, float3(0.2126, 0.7152, 0.0722));
}

// Blurring dulls colors.
float3 vivid(float3 color) {
    float gray = dot(color, 1.0 / 3.0);
    return saturate(gray + (color - gray) * 1.35);
}

// Whatever is behind the pane, what is written on it stays readable: bright colors are
// compressed below `glass_brightest`, and dark ones are left as they are.
float3 calmed(float3 color, float brightest) {
    static const float KNEE = 0.55;
    float lit = max(luminance(color), 1e-5);
    float share = lit / brightest;
    if (share <= KNEE) {
        return color;
    }
    float kept = KNEE + (1.0 - KNEE) * (1.0 - exp((KNEE - share) / (1.0 - KNEE)));
    kept *= brightest;
    // Scaling a color by `s` scales its luminance by at most `s` to the power of 2.2.
    return color * pow(kept / lit, 1.0 / 2.2);
}

// What the pane shows of a premultiplied color behind it. The hole in the window is made
// smaller, and what is left of it counts as white, since anything can be behind the window.
// See `Glass::brightest_gray`.
float4 behind_glass(float4 behind) {
    float alpha = clamp(behind.a, 1e-3, 1.0);
    float3 color = vivid(behind.rgb / alpha);
    float hole = (1.0 - alpha) * glass_through;
    alpha = 1.0 - hole;
    float gray = max(1.055 * pow(glass_brightest, 1.0 / 2.4) - 0.055 - hole, 0.03) / alpha;
    float brightest = min(pow((gray + 0.055) / 1.055, 2.4), glass_brightest);
    return float4(calmed(color, brightest) * alpha, alpha);
}

float noise(float2 position) {
    return frac(52.9829189 * frac(dot(position, float2(0.06711056, 0.00583715))));
}

// How dark the shadow around the pane is.
float shadow_at(float2 at, float2 half_size, float radius) {
    if (glass_elevation <= 0.0) {
        return 0.0;
    }
    float2 below = float2(0.0, glass_elevation * 0.45);
    float wide = glass_elevation * 0.95;
    float away = rounded_distance(at - below, half_size - wide * 0.2, radius);
    float soft = 1.0 - smoothstep(-wide * 0.6, wide * 1.6, away);
    float tight = 1.0 - smoothstep(0.0, 3.0, rounded_distance(at - float2(0.0, 1.0), half_size, radius));
    return soft * soft * 0.38 + tight * 0.1;
}

struct GlassOutput {
    float4 color: SV_Target0;
    // How much of what was there before is replaced.
    float4 covered: SV_Target1;
};

GlassOutput replace(float4 color, float covered) {
    GlassOutput output;
    output.color = color * glass_presence;
    output.covered = covered * glass_presence;
    return output;
}

GlassOutput glass_fragment(float4 position: SV_Position) {
    float2 half_size = (glass_bounds.zw - glass_bounds.xy) * 0.5;
    float2 at = position.xy - (glass_bounds.xy + glass_bounds.zw) * 0.5;
    float grain = (noise(position.xy) - 0.5) / 255.0;

    if (glass_kind == KIND_VEIL) {
        float4 color = behind_glass(read_soft(position.xy));
        color.rgb += grain * color.a;
        // The left edge fades as well, where the veil ends in the middle of the window.
        float2 left = saturate(float2(position.x - glass_bounds.x, glass_bounds.w - position.y) / glass_bezel);
        left = left * left * (3.0 - 2.0 * left);
        return replace(color * left.x * left.y, left.x * left.y);
    }

    float radius = min(glass_radius, min(half_size.x, half_size.y));
    float away = rounded_distance(at, half_size, radius);
    float inside = saturate(0.5 - away);
    float shadow = shadow_at(at, half_size, radius) * (1.0 - inside);
    if (glass_kind == KIND_SHADOW || inside <= 0.0) {
        return replace(float4(0.0, 0.0, 0.0, shadow), shadow);
    }

    // The rim is a quarter of a circle: flat where it meets the face, upright at the edge.
    float deep = max(-away, 0.0);
    float tilt = saturate(1.0 - deep / glass_bezel);
    float2 way = outward(at, half_size, radius);
    float upright = sqrt(1.0 - tilt * tilt);
    // Light turns by the difference of the angles before and after entering the glass, and
    // travels sideways through its thickness.
    float turn = asin(min(tilt, 0.999)) - asin(tilt / 1.5);
    float bend = tan(turn) * (upright + 0.8) * glass_bezel;
    // Colors turn by slightly different angles.
    float2 at_red = position.xy - way * bend * 0.93;
    float2 at_green = position.xy - way * bend;
    float2 at_blue = position.xy - way * bend * 1.07;
    float4 color;
    if (tilt > 0.0) {
        float4 soft = read_soft(at_green);
        soft.r = read_soft(at_red).r;
        soft.b = read_soft(at_blue).b;
        float4 clear = read_clear(at_green);
        clear.r = read_clear(at_red).r;
        clear.b = read_clear(at_blue).b;
        // Near the edge the picture is squeezed, so it can be clearer and still not distract.
        color = lerp(soft, clear, tilt * 0.6);
    } else {
        color = read_soft(position.xy);
    }
    color = behind_glass(color);
    float height = saturate(0.5 + at.y / (2.0 * half_size.y));
    color = lerp(color, float4(glass_gray.xxx, 1.0), glass_cover * lerp(1.0, 0.7, height));

    // A light at the top left, which also reaches the opposite corner through the glass.
    float2 light = normalize(float2(-0.55, -0.85));
    float facing = dot(way, light);
    float lit = 0.16 + 0.7 * pow(saturate(facing), 1.6) + 0.42 * pow(saturate(-facing), 2.4);
    float2 to_pointer = at - glass_pointer;
    float spread = 6.5 * glass_bezel;
    float touched = exp(-dot(to_pointer, to_pointer) / (2.0 * spread * spread));
    float thickness = clamp(glass_bezel * 0.08, 1.0, 2.4);
    float edge = saturate(thickness + 0.5 - deep);
    float glow = edge * (lit + 0.7 * touched) + tilt * tilt * tilt * (0.05 + 0.12 * lit + 0.1 * touched);
    color = lerp(color, 1.0, saturate(glow * glass_rim));

    color.rgb += grain;
    color *= inside;
    color.a += shadow;
    return replace(color, inside + shadow);
}
