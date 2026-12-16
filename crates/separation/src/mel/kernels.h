// The shaders are part of the binary. Only model tensor data is downloaded.
// Float reductions, half matrix math. Widths always count scalar components.
R"metal(
#include <metal_stdlib>
using namespace metal;

kernel void inputs(device const float *z, device const half *gamma, device half *y,
                   constant uint4 &p, uint tid [[thread_position_in_grid]]) {
    const uint row=tid/32, lane=tid%32, width=p.x;
    const uint start=row*4100+p.y;
    float ss=0;
    for(uint i=lane;i<width;i+=32) {
        float v=z[start+i]; ss+=v*v;
    }
    float scale=rsqrt(simd_sum(ss)/float(width)+1e-12f);
    for(uint i=lane;i<width;i+=32)
        y[row*width+i]=half(z[start+i]*scale*float(gamma[i]));
}

kernel void split_bias(device const half *x, device const half *b, device half *y,
                       constant uint4 &p, uint i [[thread_position_in_grid]]) {
    y[p.x+i]=x[i]+b[i%384];
}

kernel void attend_input(device const half *h, device const half *gamma, device half *y,
                         constant uint4 &p, uint tid [[thread_position_in_grid]]) {
    uint lane=tid%32, at=(tid/32)*384+lane;
    float ss=0;
    for(uint j=0;j<384;j+=32) {
        float v=h[p.x+at+j]; ss+=v*v;
    }
    float scale=rsqrt(simd_sum(ss)/384.0f+1e-12f);
    for(uint j=0;j<384;j+=32)
        y[at+j]=half(float(h[p.x+at+j])*scale*float(gamma[lane+j]));
}

// Pack projected heads into contiguous, aligned matrices. Padded positions
// are masked before softmax and discarded when unpacking.
kernel void heads(device const half2 *x, device half2 *y, device const float2 *rot,
                  constant uint4 &p, uint tid [[thread_position_in_grid]]) {
    uint d=tid%32, pos=(tid/32)%p.y, hb=tid/(32*p.y);
    if(pos>=p.x){ y[tid]=half2(0); return; }
    half2 v=x[((hb/8*p.x+pos)*8+hb%8)*32+d];
    if(p.z) {
        float2 a=rot[pos*32+d], t=float2(v);
        v=half2(a.x*t+a.y*float2(-t.y,t.x));
    }
    y[tid]=v;
}

kernel void normalize_scores(device half *s, constant uint4 &p,
                             uint tid [[thread_position_in_grid]]) {
    uint row=tid/32,lane=tid%32,base=row*p.y;
    float peak=-65504.0f;
    for(uint i=lane;i<p.x;i+=32) peak=max(peak,float(s[base+i]));
    peak=simd_max(peak);
    float sum=0;
    for(uint i=lane;i<p.x;i+=32) sum+=exp(float(s[base+i])-peak);
    float inv=1.0f/simd_sum(sum);
    for(uint i=lane;i<p.y;i+=32)
        s[base+i]=i<p.x ? half(exp(float(s[base+i])-peak)*inv) : 0.0h;
}

kernel void gates(device const half *z, device const half *g, device const half *b,
                  device half *out, constant uint4 &p, uint i [[thread_position_in_grid]]) {
    uint t=i/512, head=(i/64)%8;
    uint row=(t/p.x*8+head)*p.y+(t%p.x);
    float v=float(g[t*8+head])+float(b[head]);
    out[i]=half(float(z[row*64+i%64])/(1.0f+exp(-v)));
}

kernel void residual(device const half *h,device const half *add,
                     device const half *gamma,device half *x,device half *y,
                     constant uint4 &p,uint tid [[thread_position_in_grid]]) {
    uint lane=tid%32,at=(tid/32)*384+lane;
    float ss=0;
    for(uint j=0;j<384;j+=32) {
        half v=h[p.x+at+j]+add[at+j];
        x[at+j]=v;
        ss+=float(v)*float(v);
    }
    float scale=rsqrt(simd_sum(ss)/384.0f+1e-12f);
    for(uint j=0;j<384;j+=32)
        y[at+j]=half(float(x[at+j])*scale*float(gamma[lane+j]));
}

kernel void activation(device half *x,device const half *bias,
                       constant uint4 &p,uint i [[thread_position_in_grid]]) {
    float v=float(x[i])+float(bias[i%1536]);
    // Half outputs saturate here. Keep the Metal fast tanh implementation
    // out of the range in which its exponent can overflow.
    float u=p.x ? v : .79788456f*v*(1.0f+.044715f*v*v);
    float t=tanh(clamp(u,-10.0f,10.0f));
    x[i]=half(p.x ? t : .5f*v*(1.0f+t));
}

kernel void finish_axis(device const half *x,device const half *y,device const half *bias,
                        device const half *gamma,device half *out,constant uint4 &p,
                        uint tid [[thread_position_in_grid]]) {
    uint lane=tid%32,t=tid/32,at=t*384+lane;
    uint dst=((t%p.y)*p.z+(t/p.y)+p.x)*384+lane;
    float ss=0;
    half vals[12];
    for(uint j=0;j<12;++j){
        uint i=at+j*32;
        half v=x[i]+(y[i]+bias[lane+j*32]);
        vals[j]=v;
        ss+=float(v)*float(v);
    }
    float scale=rsqrt(simd_sum(ss)/384.0f+1e-12f);
    for(uint j=0;j<12;++j)
        out[dst+j*32]=half(float(vals[j])*scale*float(gamma[lane+j*32]));
}

// Two adjacent bands can cover a bin. The CPU serializes dispatches and
// provides the reciprocal coverage. Complex multiplication retains phase.
kernel void masks(device const half2 *x, device const half2 *bias,device const float2 *mix,
                  device float2 *out,device const float *inv,constant uint4 &p,
                  uint i [[thread_position_in_grid]]) {
    uint row=i/p.x, col=i%p.x, idx=row*p.x*2+col;
    float2 a=float2(x[idx])+float2(bias[col]);
    float2 b=float2(x[idx+p.x])+float2(bias[col+p.x]);
    float2 m=a/(1+exp(-b));
    uint k=row*2050+p.y*2+col;
    float2 v=mix[k];
    out[k]+=(v.x*m+v.y*float2(-m.y,m.x))*inv[p.y+col/2];
}
)metal"
