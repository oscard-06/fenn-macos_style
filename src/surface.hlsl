// Draws a picture on a mesh, with rounded corners cut out. The corners are measured in the
// picture's own pixels, so that their edge stays one screen pixel soft however far the
// picture is squeezed.

cbuffer Frame : register(b0) { float2 screen; float2 size; float radius; float strength; float opaque; float fine; };
Texture2D picture : register(t0);
SamplerState smooth_ : register(s0);
struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
V vs(float2 at : POSITION, float2 uv : TEXCOORD0) {
    V o;
    o.at = float4(at.x / screen.x * 2 - 1, 1 - at.y / screen.y * 2, 0, 1);
    o.uv = uv;
    return o;
}
float4 ps(V i) : SV_Target {
    float2 q = abs(i.uv - 0.5) * size - size * 0.5 + radius;
    float d = length(max(q, 0)) + min(max(q.x, q.y), 0) - radius;
    float a = saturate(0.5 - d / max(length(float2(ddx(d), ddy(d))), 1e-4));
    float4 c;
    if (fine > 0) {
        // Averages the very pixels under this one. A mipmap alone is up to twice too soft.
        float2 dx = ddx(i.uv), dy = ddy(i.uv);
        float level = max(log2(max(length(dx * size), length(dy * size))) - 2, 0);
        c = 0;
        for (int n = 0; n < 16; n++) {
            float2 part = (float2(n % 4, n / 4) - 1.5) / 4;
            c += picture.SampleLevel(smooth_, i.uv + dx * part.x + dy * part.y, level) / 16;
        }
    } else {
        c = picture.Sample(smooth_, i.uv);
    }
    c.a = max(c.a, opaque);
    return c * a * strength;
}
