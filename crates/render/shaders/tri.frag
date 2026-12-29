#version 450
layout(location = 0) in vec3 color;
layout(location = 1) in vec3 world;
layout(location = 0) out vec4 frag;
void main() {
    vec3 t = floor(world * 16.0 + 0.01);
    float n = fract(sin(dot(mod(t, 64.0), vec3(12.99, 78.23, 37.72))) * 43758.5);
    vec3 c = color * (0.86 + 0.2 * n);
    float fog = smoothstep(45.0, 100.0, 1.0 / gl_FragCoord.w);
    frag = vec4(mix(c, vec3(0.55, 0.72, 0.9), fog), 1.0);
}
