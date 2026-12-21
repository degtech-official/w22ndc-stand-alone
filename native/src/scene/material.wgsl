// Static visual texture. Uses the same integer samples as the CPU worker.
@group(0) @binding(0) var output_tile: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var larger: texture_2d<f32>;

fn grain(n:u32)->u32 {
    var value = n + 772926757u;
    value = (value ^ (value>>16u))*2246822519u;
    value = (value ^ (value>>13u))*3266489917u;
    return value ^ (value>>16u);
}
fn sample_xy(x:u32,y:u32)->u32 {
    return grain((x&255u)+((y&255u)<<8u)) & 255u;
}
fn octave(x:u32,y:u32,k:u32,mask:u32)->u32 {
    let i=x>>k;
    let j=y>>k;
    let next_i=(i+1u)&mask;
    let next_j=(j+1u)&mask;
    let step=1u<<k;
    let u=x&(step-1u);
    let v=y&(step-1u);
    let a=(sample_xy(i,j)*(step-u)+sample_xy(next_i,j)*u)>>k;
    let b=(sample_xy(i,next_j)*(step-u)+sample_xy(next_i,next_j)*u)>>k;
    return (a*(step-v)+b*v)>>k;
}
@compute @workgroup_size(8,8,1)
fn coat(@builtin(global_invocation_id) id: vec3<u32>){
    let size=textureDimensions(output_tile);
    if(any(id.xy>=size)){return;}
    let x=id.x;
    let y=id.y;
    let k=firstLeadingBit(size.x)-8u;
    let grit=grain(65536u+x+y*size.x);
    let wide=octave(x,y,k+3u,31u);
    let fine=octave(x,y,k,255u);
    let stripe=grain(((y&255u)<<8u)+((x>>(k+3u))&255u));
    let score=select(0u,35u,stripe%55u==0u);
    let wear=(grit>>16u)&255u;
    let rgba=vec4<u32>(grit&255u,(2u*wide+fine)/3u,(fine+((grit>>8u)&255u))/2u,max(wear,score)-score);
    textureStore(output_tile,id.xy,vec4<f32>(rgba)/255.0);
}
@compute @workgroup_size(8,8,1)
fn reduce(@builtin(global_invocation_id) id: vec3<u32>){
    if(any(id.xy>=textureDimensions(output_tile))){return;}
    let p=vec2<i32>(id.xy)*2;
    let sum=textureLoad(larger,p,0)
        +textureLoad(larger,p+vec2<i32>(1,0),0)
        +textureLoad(larger,p+vec2<i32>(0,1),0)
        +textureLoad(larger,p+vec2<i32>(1,1),0);
    textureStore(output_tile,id.xy,floor((round(sum*255.0)+2.0)*0.25)/255.0);
}
