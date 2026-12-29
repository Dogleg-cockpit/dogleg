import { LoadingManager, Mesh, Vector3, Box3, type Object3D } from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OBJLoader } from "three/examples/jsm/loaders/OBJLoader.js";
import type { Face, Point } from "./airframe";

// Local geometry only. Drop materials and texture references before parsing.
export async function meshFrom(file: File) {
  if (file.size > 16 * 1024 * 1024) throw Error("Use a mesh below 16 MiB.");
  const manager = new LoadingManager().setURLModifier(() => {
    throw Error("External assets are disabled.");
  });
  let obj: Object3D;
  if (/\.obj$/i.test(file.name))
    obj = new OBJLoader(manager).parse(await file.text());
  else {
    const data = await file.arrayBuffer(),
      header = new DataView(data);
    if (
      header.getUint32(0, true) !== 0x46546c67 ||
      header.getUint32(4, true) !== 2
    )
      throw Error("Choose a GLB 2.0 or OBJ model.");
    const n = header.getUint32(12, true);
    const json = JSON.parse(
      new TextDecoder().decode(new Uint8Array(data, 20, n))
    );
    if (
      json.buffers?.length !== 1 ||
      json.buffers[0].uri ||
      json.extensionsRequired?.length
    )
      throw Error("Use a self-contained uncompressed GLB.");
    for (const field of [
      "materials",
      "images",
      "textures",
      "animations",
      "skins",
      "extensions",
    ])
      delete json[field];
    for (const node of json.nodes || []) {
      delete node.skin;
      delete node.extensions;
    }
    for (const mesh of json.meshes)
      for (const p of mesh.primitives) {
        delete p.material;
        delete p.extensions;
        delete p.targets;
        p.attributes = { POSITION: p.attributes.POSITION };
      }
    const bytes = new TextEncoder().encode(JSON.stringify(json));
    const len = Math.ceil(bytes.length / 4) * 4;
    const clean = new Uint8Array(20 + len + data.byteLength - 20 - n);
    clean.fill(32);
    clean.set(new Uint8Array(data, 0, 20));
    clean.set(bytes, 20);
    clean.set(new Uint8Array(data, 20 + n), 20 + len);
    const view = new DataView(clean.buffer);
    view.setUint32(8, clean.length, true);
    view.setUint32(12, len, true);
    obj = (await new GLTFLoader(manager).parseAsync(clean.buffer, "")).scene;
  }
  obj.updateMatrixWorld(true);
  const bounds = new Box3().setFromObject(obj, true),
    center = bounds.getCenter(new Vector3()),
    size = bounds.getSize(new Vector3());
  const scale = 95 / Math.max(size.x, size.y, size.z),
    faces: Face[] = [];
  obj.traverseVisible((node) => {
    if (!(node instanceof Mesh)) return;
    const g = node.geometry,
      pos = g.getAttribute("position"),
      idx = g.index,
      count = idx?.count ?? pos.count;
    if (count / 3 + faces.length > 50000)
      throw Error("Simplify to 50,000 triangles or fewer.");
    for (let i = 0; i + 2 < count; i += 3) {
      const p = [0, 1, 2].map((j) => {
        const v = new Vector3()
          .fromBufferAttribute(pos, idx ? idx.getX(i + j) : i + j)
          .applyMatrix4(node.matrixWorld)
          .sub(center)
          .multiplyScalar(scale);
        if (!Number.isFinite(v.length())) throw Error("Invalid mesh.");
        return v.toArray() as Point;
      });
      faces.push({ p, tone: 1 });
    }
  });
  if (!faces.length) throw Error("No triangles found.");
  return faces;
}
