// Offline Apple GPU backend for the pinned Kim Vocal 2 Mel-Band RoFormer.
// No device I/O, Python, model graph downloads, or playback-thread work.
// See docs/stems-testflight.md for attribution, precision and test details.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <MetalPerformanceShaders/MetalPerformanceShaders.h>
#import <CommonCrypto/CommonDigest.h>
#if TARGET_OS_IOS
#include <os/proc.h>
#endif
#include <algorithm>
#include <cmath>
#include <initializer_list>
#include <utility>
#include <memory>

using Buf = id<MTLBuffer>;
using Command = id<MTLCommandBuffer>;
using Params = simd_uint4;
static constexpr int frames=801, bins=1025, bands=60, hidden=384;
static constexpr size_t samples=frames*bins*4;
// Keep the attention batches short on the same GPU that displays the decks.
// These axes consist of independent matrices. Smaller batches use less
// scratch without changing sequence length, model weights or audio overlap.
static constexpr unsigned timeBatch=2, frequencyBatch=40, paddedFrames=804;
static constexpr int maxRows=frequencyBatch*bands;
static_assert(maxRows>=timeBatch*paddedFrames);
static const char *shader =
#include "kernels.h"
;

extern "C" uint64_t fr_available_memory() {
#if TARGET_OS_IOS && !TARGET_OS_SIMULATOR
    // Zero on a device can mean the process is already over its dirty
    // memory limit. Do not turn that into permission to load both models.
    return os_proc_available_memory();
#else
    return UINT64_MAX;
#endif
}

namespace {
void require(bool ok,NSString *reason) {
    if (!ok) @throw [NSException exceptionWithName:@"FRIsolation" reason:reason userInfo:nil];
}
// These commands share tracked scratch buffers on a single ordered Metal
// queue. Encode the next batch while the GPU runs, without accumulating an
// entire prediction's worth of MPS resources or losing asynchronous errors.
struct Submissions {
    static constexpr unsigned limit=2;
    Command pending[limit]={};
    unsigned next=0;

    static void check(Command c) {
        require(c.status==MTLCommandBufferStatusCompleted,
                c.error.localizedDescription ?: @"Interrupted isolation");
    }

    void submit(Command c) {
        require(c!=nil,@"Command queue unavailable");
        if (Command previous=pending[next]) {
            [previous waitUntilCompleted];
            check(previous);
        }
        [c commit];
        pending[next]=c;
        next=(next+1)%limit;
    }

    void drain() {
        for (Command c:pending) if (c) [c waitUntilCompleted];
    }

    void verify() {
        for (Command c:pending) if (c) check(c);
    }
};

struct Model {
    id<MTLDevice> device=MTLCreateSystemDefaultDevice();
    id<MTLCommandQueue> queue;
    NSMutableDictionary<NSString*,id<MTLComputePipelineState>> *ops=[NSMutableDictionary new];
    NSMutableDictionary<NSString*,Buf> *weights=[NSMutableDictionary new];
    NSMutableDictionary<NSString*,MPSMatrixMultiplication*> *products=[NSMutableDictionary new];
    Buf mix, output, inv, rotations, h, h2, x, y, tmp, ff, gate, q, k, v, att, scores;
    unsigned start[bands], width[bands];
    Buf bytes(size_t len) {
        Buf b=[device newBufferWithLength:len options:MTLResourceStorageModeShared];
        require(b!=nil,@"Insufficient memory for isolation");
        return b;
    }
    Buf halves(size_t n) { return bytes(n*2); }
    Buf weight(NSString *name,int n) {
        Buf b=weights[name];
        require(b && b.length==n*sizeof(__fp16),name);
        return b;
    }

    void load(NSString *path) {
        @autoreleasepool {
            NSData *data=[NSData dataWithContentsOfFile:path options:NSDataReadingMappedAlways error:nil];
            require(data.length==456483463,@"Model size");
            unsigned char digest[32];
            CC_SHA256(data.bytes,(CC_LONG)data.length,digest);
            const uint8_t expected[]={0x31,0x2c,0x38,0xe5,0xb6,0x98,0xf8,0xdf,0xaa,0x4d,0x60,0x64,0xe8,0xf7,0x90,0x10,
                                      0x74,0x48,0x25,0x82,0x89,0x17,0x87,0x1a,0x9d,0x22,0x67,0x3a,0x43,0xeb,0x7f,0xe5};
            require(!memcmp(digest,expected,32),@"Vocal model checksum");
            const char *raw=(const char *)data.bytes;
            uint64_t len;
            memcpy(&len,raw,8);
            require(len<data.length-8,@"Header bounds");
            NSData *header=[NSData dataWithBytes:raw+8 length:len];
            NSDictionary *records=[NSJSONSerialization JSONObjectWithData:header options:0 error:nil];
            for (NSString *name in records) {
                if ([name isEqualToString:@"__metadata__"] || [name hasSuffix:@"rotary_embed.freqs"]) continue;
                NSDictionary *entry=records[name];
                require([entry[@"dtype"] isEqual:@"BF16"],name);
                NSArray *range=entry[@"data_offsets"];
                size_t lo=[range[0] unsignedLongValue],hi=[range[1] unsignedLongValue];
                require(lo<hi && hi<=data.length-len-8 && !(lo&1) && !(hi&1),name);
                // The pinned file has an odd length. Read BF16 words safely
                // even when the JSON header leaves their base unaligned.
                const char *src=raw+8+len+lo;
                Buf buffer=bytes(hi-lo);
                __fp16 *dst=(__fp16 *)buffer.contents;
                for (size_t i=0;i<(hi-lo)/2;++i) {
                    uint16_t bf;
                    memcpy(&bf,src+2*i,2);
                    uint32_t bits=uint32_t(bf)<<16;
                    float f;
                    memcpy(&f,&bits,4);
                    dst[i]=f;
                }
                weights[name]=buffer;
            }
        }
    }

    void init(NSString *path) {
        require(device && MPSSupportsMTLDevice(device),@"GPU unavailable");
        queue=[device newCommandQueue];
        NSError *err=nil;
        id<MTLLibrary> lib=[device newLibraryWithSource:[NSString stringWithUTF8String:shader] options:nil error:&err];
        require(lib!=nil,err.localizedDescription);
        for (NSString *name in lib.functionNames) {
            id<MTLComputePipelineState> op=[device newComputePipelineStateWithFunction:[lib newFunctionWithName:name] error:&err];
            require(op && op.threadExecutionWidth==32,err.localizedDescription ?: @"Unsupported GPU lane width");
            ops[name]=op;
        }
        load(path);
        mix=bytes(samples*4);
        output=bytes(samples*4);
        inv=bytes(bins*4);
        rotations=bytes(frames*64*4);
        h=halves(bands*frames*hidden);
        h2=halves(bands*frames*hidden);
        x=halves(maxRows*hidden); y=halves(maxRows*hidden);
        tmp=halves(std::max(maxRows*512,frames*1536));
        ff=halves(maxRows*1536);
        gate=halves(maxRows*8);
        q=halves(maxRows*512); k=halves(maxRows*512);
        v=halves(maxRows*512); att=halves(maxRows*512);
        scores=halves(8*std::max(timeBatch*paddedFrames*paddedFrames,frequencyBatch*bands*bands));
        auto angle=(float*)rotations.contents;
        for(int t=0;t<frames;++t) for(int d=0;d<32;++d) {
            double a=t*pow(10000.,-d/32.);
            angle[t*64+d*2]=cos(a);
            angle[t*64+d*2+1]=sin(a);
        }
        const double step=log(6.4)/27;
        auto edge=[step](int b) {
            double m=(15+log(22.05)/step)*b/61.;
            return (m<15 ? m*200./3 : 1000.*exp((m-15)*step))*2048./44100.;
        };
        auto cover=(float*)inv.contents;
        std::fill(cover,cover+bins,0.f);
        for(int b=0;b<bands;b++) {
            start[b]=b?(unsigned)floor(edge(b))+1:0;
            int end=b==bands-1?bins:(int)ceil(edge(b+2));
            width[b]=end-start[b];
            require(width[b]>0 && width[b]*4*frames<=maxRows*hidden && end<=bins,@"Band width");
            for(int f=start[b];f<end;++f) cover[f]+=1;
        }
        for(int f=0;f<bins;++f) {
            require(cover[f]>0,@"Empty frequency band");
            cover[f]=1.f/cover[f];
        }
    }

    void kernel(Command c, NSString *name, unsigned n, std::initializer_list<Buf> args, Params p) {
        id<MTLComputeCommandEncoder> enc=[c computeCommandEncoder];
        id<MTLComputePipelineState> op=ops[name];
        require(enc && op,name);
        [enc setComputePipelineState:op];
        int j=0;
        for(Buf b:args) [enc setBuffer:b offset:0 atIndex:j++];
        [enc setBytes:&p length:sizeof(p) atIndex:j];
        [enc dispatchThreads:MTLSizeMake(n,1,1) threadsPerThreadgroup:MTLSizeMake(128,1,1)];
        [enc endEncoding];
    }

    static MPSMatrix *matrix(Buf buf,unsigned rows,unsigned cols,unsigned count,size_t offset=0) {
        size_t stride=cols*2, plane=rows*stride;
        require(offset+count*plane<=buf.length,@"Matrix bounds");
        MPSMatrixDescriptor *d=[MPSMatrixDescriptor matrixDescriptorWithRows:rows columns:cols matrices:count
            rowBytes:stride matrixBytes:plane dataType:MPSDataTypeFloat16];
        return [[MPSMatrix alloc] initWithBuffer:buf offset:offset descriptor:d];
    }

    void multiply(Command c,Buf a,Buf b,Buf out,unsigned m,unsigned n,unsigned inner,
                  unsigned batch=1, bool trans=true,double scale=1,size_t offset=0) {
        NSString *key=[NSString stringWithFormat:@"%u/%u/%u/%u/%d/%g",m,n,inner,batch,trans,scale];
        MPSMatrixMultiplication *op=products[key];
        if(!op) {
            op=[[MPSMatrixMultiplication alloc] initWithDevice:device transposeLeft:NO transposeRight:trans
                resultRows:m resultColumns:n interiorColumns:inner alpha:scale beta:0];
            op.batchSize=batch;
            products[key]=op;
        }
        [op encodeToCommandBuffer:c leftMatrix:matrix(a,m,inner,batch,offset)
            rightMatrix:matrix(b,trans?n:inner,trans?inner:n,batch) resultMatrix:matrix(out,m,n,batch)];
    }

    void dense(Command c,Buf a,Buf out,NSString *p,int m,int n,int inner,size_t offset=0) {
        multiply(c,a,weight([p stringByAppendingString:@".weight"],n*inner),out,m,n,inner,1,true,1,offset);
    }

    void axis(unsigned layer,unsigned axis,Submissions &commands) {
        NSString *prefix=[NSString stringWithFormat:@"layers.%u.%u",layer,axis];
        NSString *a=[prefix stringByAppendingString:@".layers.0.0."];
        NSString *f=[prefix stringByAppendingString:@".layers.0.1.net."];
        unsigned rows=axis?frames:bands, time=axis?bands:frames;
        unsigned padded=axis?bands:paddedFrames, step=axis?frequencyBatch:timeBatch;
        for(unsigned first=0;first<rows;first+=step) @autoreleasepool {
            Command c=[queue commandBuffer];
            unsigned batch=std::min(rows-first,step), heads=batch*8;
            unsigned m=batch*time, offset=first*time*hidden;
            auto aw=[&](NSString *s,int n) { return weight([a stringByAppendingString:s],n); };
            auto fw=[&](NSString *s,int n) { return weight([f stringByAppendingString:s],n); };
            kernel(c,@"attend_input",m*32,{h,aw(@"norm.gamma",384),y},{offset});
            dense(c,y,gate,[a stringByAppendingString:@"to_gates"],m,8,384);
            auto pack=[&](NSString *s,Buf dst,unsigned rotate) {
                dense(c,y,tmp,[a stringByAppendingString:s],m,512,384);
                kernel(c,@"heads",heads*padded*32,{tmp,dst,rotations},{time,padded,rotate});
            };
            pack(@"to_q",q,1); pack(@"to_k",k,1); pack(@"to_v",v,0);
            multiply(c,q,k,scores,padded,padded,64,heads,true,.125);
            kernel(c,@"normalize_scores",heads*padded*32,{scores},{time,padded});
            multiply(c,scores,v,att,padded,64,padded,heads,false);
            kernel(c,@"gates",m*512,{att,gate,aw(@"to_gates.bias",8),tmp},{time,padded});
            dense(c,tmp,q,[a stringByAppendingString:@"to_out.0"],m,384,512);
            kernel(c,@"residual",m*32,{h,q,fw(@"0.gamma",384),x,y},{offset});
            dense(c,y,ff,[f stringByAppendingString:@"1"],m,1536,384);
            kernel(c,@"activation",m*1536,{ff,fw(@"1.bias",1536)},{0});
            dense(c,ff,y,[f stringByAppendingString:@"4"],m,384,1536);
            kernel(c,@"finish_axis",m*32,{x,y,fw(@"4.bias",384),weight([prefix stringByAppendingString:@".norm.gamma"],384),h2},{first,time,rows});
            commands.submit(c);
        }
        std::swap(h,h2);
    }

    void encode(Submissions &commands) {
        for(unsigned first=0;first<bands;first+=6) @autoreleasepool {
            Command c=[queue commandBuffer];
            for(unsigned b=first;b<first+6;++b) {
                NSString *p=[NSString stringWithFormat:@"band_split.to_features.%u.",b];
                unsigned w=width[b]*4;
                kernel(c,@"inputs",frames*32,{mix,weight([p stringByAppendingString:@"0.gamma"],w),x},{w,start[b]*4});
                dense(c,x,y,[p stringByAppendingString:@"1"],frames,384,w);
                kernel(c,@"split_bias",frames*384,{y,weight([p stringByAppendingString:@"1.bias"],384),h},{b*frames*384});
            }
            commands.submit(c);
        }
        for(unsigned i=0;i<6;i++) {
            axis(i,0,commands);
            axis(i,1,commands);
        }
        for(unsigned first=0;first<bands;first+=2) @autoreleasepool {
            Command c=[queue commandBuffer];
            for(unsigned b=first;b<first+2;++b) {
                NSString *p=[NSString stringWithFormat:@"mask_estimators.0.to_freqs.%u.0.",b];
                auto bias=[&](NSString *s,int n) { return weight([p stringByAppendingString:s],n); };
                dense(c,h,ff,[p stringByAppendingString:@"0"],frames,1536,384,b*frames*384*2);
                kernel(c,@"activation",frames*1536,{ff,bias(@"0.bias",1536)},{1});
                dense(c,ff,tmp,[p stringByAppendingString:@"2"],frames,1536,1536);
                kernel(c,@"activation",frames*1536,{tmp,bias(@"2.bias",1536)},{1});
                unsigned w=width[b]*8;
                dense(c,tmp,ff,[p stringByAppendingString:@"4"],frames,w,1536);
                kernel(c,@"masks",frames*w/4,{ff,bias(@"4.bias",w),mix,output,inv},{w/4,start[b]});
            }
            commands.submit(c);
        }
    }

    void predict(const float *in,float *out) {
        memcpy(mix.contents,in,samples*4);
        memset(output.contents,0,samples*4);
        Submissions commands;
        @try {
            encode(commands);
        } @finally {
            // Never leave GPU work touching shared buffers after a failure.
            commands.drain();
        }
        commands.verify();
        memcpy(out,output.contents,samples*4);
    }
};
}

extern "C" void *fr_mel_create(const char *path) {
    @autoreleasepool {
        @try {
            std::unique_ptr<Model> m(new Model());
            m->init([NSString stringWithUTF8String:path]);
            return m.release();
        } @catch(NSException *e) {
            NSLog(@"FR-OS vocal model unavailable: %@",e.reason);
            return nullptr;
        }
    }
}
extern "C" int fr_mel_predict(void *ctx,const float *input,float *output) {
    if(!ctx || !input || !output) return -1;
    @autoreleasepool {
        @try {
            static_cast<Model *>(ctx)->predict(input,output);
            return 0;
        } @catch(NSException *e) {
            NSLog(@"FR-OS vocal pass interrupted: %@",e.reason);
            return -1;
        }
    }
}
extern "C" void fr_mel_free(void *ctx) {
    @autoreleasepool { delete static_cast<Model *>(ctx); }
}
