#version 450
layout(push_constant) uniform P { mat4 mvp; };
layout(location = 0) in vec3 pos;
layout(location = 1) in vec3 col;
layout(location = 0) out vec3 color;
layout(location = 1) out vec3 world;
void main() { gl_Position = mvp * vec4(pos, 1.0); color = col; world = pos; }
