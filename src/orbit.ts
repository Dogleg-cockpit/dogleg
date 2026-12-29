// Local view of normalized triangle positions. No material, texture or file paths.
export function orbit(bytes: ArrayBuffer, toolStart = bytes.byteLength / 6) {
  const verts = new Int16Array(bytes);
  if (!verts.length || verts.length % 9) throw Error("Invalid mesh");
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    antialias: true,
    preserveDrawingBuffer: false,
  });
  if (!gl) throw Error("WebGL2 unavailable");
  const program = gl.createProgram()!;
  function shader(kind: number, code: string) {
    const s = gl!.createShader(kind)!;
    gl!.shaderSource(s, "#version 300 es\n" + code);
    gl!.compileShader(s);
    if (!gl!.getShaderParameter(s, gl!.COMPILE_STATUS))
      throw Error(gl!.getShaderInfoLog(s) || "shader");
    gl!.attachShader(program, s);
    gl!.deleteShader(s);
  }
  shader(
    gl.VERTEX_SHADER,
    `layout(location=0) in vec3 p;
 uniform mat3 rot;
 uniform vec4 fit;
 out vec3 point;
 void main(){
   point=rot*p;
   gl_Position=vec4((point.xy-fit.xy)*fit.zw,-point.z*.5,1.);
 }`
  );
  shader(
    gl.FRAGMENT_SHADER,
    `precision highp float;
 in vec3 point;out vec4 color; uniform bool tool;
 void main(){
   vec3 n=normalize(cross(dFdx(point),dFdy(point)));
   float l=.14+.65*max(dot(n,vec3(-.37,.74,.54)),0.)+.38*(1.-abs(n.z));
   color=tool ? vec4(vec3(.47,.14,.08)+l*vec3(.51,.70,.33),1.) : vec4(vec3(.03,.14,.23)+l*vec3(.165,.70,.765),1.);
 }`
  );
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS))
    throw Error("Program failed");
  gl.useProgram(program);
  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, verts, gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.SHORT, true, 0, 0);
  gl.enable(gl.DEPTH_TEST);
  const matrix = gl.getUniformLocation(program, "rot"),
    fit = gl.getUniformLocation(program, "fit");
  // Sample positions once to bound framing cost during rotation.
  const points: number[] = [];
  const stride = 3 * Math.max(1, Math.floor(verts.length / 90000));
  for (let i = 0; i < verts.length; i += stride)
    points.push(verts[i] / 32767, verts[i + 1] / 32767, verts[i + 2] / 32767);
  return {
    draw(c: HTMLCanvasElement, yaw: number, pitch: number) {
      const w = c.width,
        h = c.height;
      if (!w || !h) return;
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
        gl.viewport(0, 0, w, h);
      }
      const a = Math.cos(yaw),
        b = Math.sin(yaw),
        d = Math.cos(pitch),
        e = Math.sin(pitch);
      let l = Infinity,
        r = -Infinity,
        t = -Infinity,
        u = Infinity;
      for (let i = 0; i < points.length; i += 3) {
        const x = points[i] * a + points[i + 2] * b,
          y = points[i] * b * e + points[i + 1] * d - points[i + 2] * a * e;
        l = Math.min(l, x);
        r = Math.max(r, x);
        t = Math.max(t, y);
        u = Math.min(u, y);
      }
      const k = 1.85 * Math.min(w / (r - l), h / (t - u));
      gl.uniformMatrix3fv(matrix, false, [
        a,
        b * e,
        -b * d,
        0,
        d,
        e,
        b,
        -a * e,
        a * d,
      ]);
      gl.uniform4f(fit, (l + r) / 2, (t + u) / 2, k / w, k / h);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      const tint = gl.getUniformLocation(program, "tool");
      gl.uniform1i(tint, 0);
      gl.drawArrays(gl.TRIANGLES, 0, toolStart);
      if (toolStart < verts.length / 3) {
        gl.uniform1i(tint, 1);
        gl.drawArrays(gl.TRIANGLES, toolStart, verts.length / 3 - toolStart);
      }
      c.getContext("2d")?.drawImage(canvas, 0, 0);
    },
    dispose() {
      gl.deleteBuffer(buf);
      gl.deleteProgram(program);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}
