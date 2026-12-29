#version 450
layout(location = 0) out vec3 color;
void main() {
    vec2 p[3] = vec2[](vec2(0.0, -0.6), vec2(0.6, 0.6), vec2(-0.6, 0.6));
    vec3 c[3] = vec3[](vec3(0.34, 0.58, 0.28), vec3(0.2, 0.42, 0.69), vec3(0.84, 0.77, 0.56));
    gl_Position = vec4(p[gl_VertexIndex], 0.0, 1.0);
    color = c[gl_VertexIndex];
}
