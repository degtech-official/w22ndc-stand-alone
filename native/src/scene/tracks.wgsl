// Match scene::motion::Belt. Every instance goes into the same opaque and
// shadow passes as a CPU-generated link. Only visual interpolation lives here.
struct Loop{
    base:mat4x4f,
    dims:vec4f,    // half straight, arc radius, half perimeter, hub height
    motion:vec2f,  // width, distance modulo full perimeter
    first:u32,
    count:u32,
    fine:u32,
    r0:u32,r1:u32,r2:u32
}
struct Instance{
    world:mat4x4f,
    tint:vec4f,
    flags:vec4f
}
@group(0) @binding(0) var<storage,read> loops:array<Loop>;
@group(0) @binding(1) var<storage,read_write> output_instances:array<Instance>;
fn box_instance(a:mat4x4f,scale:vec3f,rise:f32,rgb:vec3f)->Instance{
    let m=mat4x4f(a[0]*scale.x,a[1]*scale.y,a[2]*scale.z,a[3]+a[1]*rise);
    return Instance(m,vec4f(rgb,1.),vec4f(6.,1.,0.,0.));
}
@compute @workgroup_size(64)
fn move_links(@builtin(global_invocation_id) id:vec3u) {
    let belt=loops[id.y];
    let i=id.x;
    if i>=belt.count{return;}
    let extent=belt.dims.x;
    let radius=belt.dims.y;
    let length=belt.dims.z;
    let mid=belt.dims.w;
    let pitch=length*2./f32(belt.count);
    let at=belt.motion.y+(f32(i)+0.5)*pitch;
    let half_turn=floor(at/length);
    let d=at-half_turn*length;
    let k=select(-1.,1.,(u32(half_turn)&1u)==0u);
    let angle=max(0.,(d-extent*2.)/radius);
    let sn=sin(angle);
    let cs=cos(angle);
    let x=select(extent+radius*sn,d-extent,d<=2.*extent);
    let pose=belt.base*mat4x4f(vec4f(k*cs,-k*sn,0.,0.),vec4f(k*sn,k*cs,0.,0.),
                             vec4f(0.,0.,1.,0.),vec4f(x*k,mid+radius*k*cs,0.,1.));
    let steel=select(vec3f(0.033,0.044,0.058),vec3f(0.051,0.061,0.084),i%2u==1u);
    let tint=select(steel,vec3f(0.31,0.158,0.064),i%14u==1u);
    let slot=belt.first+i*(1u+belt.fine);
    let depth=2.*(mid-radius);
    output_instances[slot]=box_instance(pose,vec3f(pitch*0.89,depth,belt.motion.x),0.,tint);
    if belt.fine==1u{
        output_instances[slot+1u]=box_instance(pose,vec3f(pitch*0.45,depth*0.28,belt.motion.x*0.74),depth*0.42,vec3f(0.021,0.033,0.040));
    }
}
