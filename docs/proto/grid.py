import numpy as np, re, sys, os
# ---- MP3 prototype window from minimp3 (CC0) ----
def proto(hdr):
    t=open(hdr).read(); i=t.index('static const float g_win[] = {'); blk=t[i+30:t.index('};',i)]
    w=np.array([float(v) for v in re.findall(r'-?\d+',blk)]).reshape(15,16)
    h=np.zeros(257)
    for r in range(1,16):
        for c in range(16):
            m=(c+1)//2; h[32*m+(r if c%2==0 else -r)]=abs(w[r-1,c])
    for m,v in enumerate([0,29,213,459,2037,5153,6574,37489,75038]): h[32*m]=v
    for m,v in enumerate([5,104,146,1567,45,9727,9975,64019]): h[32*m+16]=v
    s=np.ones(257); s[:86]=-1; s[144:201]=-1
    h=h*s
    return np.concatenate([h,h[255:0:-1]])/65536.0
CS=np.array([0.85749293,0.88174200,0.94962865,0.98331459,0.99551782,0.99916056,0.99989920,0.99999316])
CA=np.array([0.51449576,0.47173197,0.31337745,0.18191320,0.09457419,0.04096558,0.01419856,0.00369997])
class MP3:
    def __init__(s,hdr):
        s.h=proto(hdr); n=np.arange(512); sb=np.arange(32)[:,None]
        s.M=(s.h*np.cos((2*sb+1)*(n-16)*np.pi/64)).T   # x[0]=newest
        n=np.arange(36);k=np.arange(18)[:,None]
        s.T=(np.sin(np.pi/36*(n+.5))*np.cos(np.pi/72*(2*n+1+18)*(2*k+1))).T
    def spec(s,x,p):           # p: 0..31 phase -> subbands [slots,32]
        x=x[p:]; nsl=(len(x)-512)//32+1
        v=np.lib.stride_tricks.sliding_window_view(x,512)[::32][:nsl]
        return v[:,::-1]@s.M
    def coefs(s,sub,g):        # g granule slot offset 0..17 -> [gr,576]
        y=sub[g:].copy(); y[1::2,1::2]*=-1
        n=(len(y)-36)//18+1
        fr=np.lib.stride_tricks.sliding_window_view(y,36,axis=0)[::18][:n]   # [gr,32,36]
        X=fr@s.T                                                            # [gr,32,18]
        a=X.copy()
        for i in range(8):
            u=X[:,1:,i]; d=X[:,:-1,17-i]
            a[:,1:,i]=u*CS[i]+s.sg*d*CA[i]; a[:,:-1,17-i]=d*CS[i]-s.sg*u*CA[i]
        return a.reshape(n,576)
    sg=1
    def scan(s,x,f0,f1):
        """returns stat[576]"""
        out=np.zeros(576)
        for p in range(32):
            sub=s.spec(x,p)
            for g in range(18):
                c=s.coefs(sub,g)[:,f0:f1]; out[p+32*g]=stat(c*s.norm)
        return out
    norm=1.0
def stat(c): return np.mean(np.log2(np.abs(c)+0.5))
def kbd(N,a):
    w=np.kaiser(N//2+1,np.pi*a); c=np.cumsum(w); r=np.sqrt(c[:-1]/c[-1]); return np.concatenate([r,r[::-1]])
def sine(N): return np.sin(np.pi/N*(np.arange(N)+.5))
def vorb(N): return np.sin(np.pi/2*sine(N)**2)
def celt(N,ov): # hop N, window len 2N with overlap ov
    z=(N-ov)//2; r=np.sin(np.pi/2*np.sin(np.pi/2*(np.arange(ov)+.5)/ov)**2)
    return np.concatenate([np.zeros(z),r,np.ones(z),np.ones(z),r[::-1],np.zeros(z)])
def mdct_frames(fr,w):         # fr [...,2N]
    N2=fr.shape[-1]; N=N2//2; n=np.arange(N2); k=np.arange(N)
    z=fr*w*np.exp(-1j*np.pi*n/N2)
    F=np.fft.fft(z,axis=-1)[...,:N]
    return np.real(F*np.exp(-1j*np.pi*(1+N)/N2*(k+.5)*1.0)) *np.sqrt(2/N)
def mdct_scan(x,w,b0,b1,maxf=24):
    N2=len(w);N=N2//2; out=np.zeros(N)
    v=np.lib.stride_tricks.sliding_window_view(x,N2)
    nf=min(maxf,(len(x)-N2-N)//N)
    for o in range(0,N):
        out[o]=stat(mdct_frames(v[o::N][:nf],w)[:,b0:b1])
    return out
def peak(s,ex=6,win=40):
    """detrended circular dip score"""
    n=len(s); e=np.concatenate([s[-win:],s,s[:win]])
    med=np.array([np.median(np.concatenate([e[i:i+win-1],e[i+win+2:i+2*win+1]])) for i in range(n)])
    d=med-s; mad=np.median(np.abs(d-np.median(d)))*1.4826+1e-9
    o=int(np.argmax(d)); return o,d[o]/mad,d[o]
