import sys,time; sys.path.insert(0,'proto')
from grid import *
import soundfile as sf, scipy.signal as ss
from multiprocessing import Pool
m=MP3('dl/minimp3.h'); m.norm=1/17.0
def bands(b0,b1,n): e=np.linspace(b0,b1,n+1).astype(int); return list(zip(e[:-1],e[1:]))
MB=bands(40,440,10); AB=bands(70,780,10)
def lg(c): return np.log2(np.abs(c)+0.5)
def st(c,B):
    l=lg(c).mean(0); return [l[a:b].mean() for a,b in B]
def comb(S,win=32):       # S [offs,bands] -> combined z
    n=len(S); e=np.pad(S,((win,win),(0,0)),mode='reflect')
    v=np.lib.stride_tricks.sliding_window_view(e,2*win+1,axis=0)[:n]
    d=np.median(v,axis=-1)-S
    mad=np.median(np.abs(d),axis=0)*1.4826+1e-4
    z=np.clip(d/mad,-6,60).sum(1)/np.sqrt(S.shape[1]); 
    z=z/(np.median(np.abs(z-np.median(z)))*1.4826+1e-9)
    o=int(np.argmax(z)); s=np.sort(z); return o,z[o],s[-2]
def mp3scan(x):
    S=np.zeros((576,len(MB)))
    for p in range(32):
        sub=m.spec(x,p)
        for g in range(18): S[p+32*g]=st(m.coefs(sub,g)/17.0,MB)
    return comb(S)
def aacscan(x,w,maxf=24):
    N=1024;S=np.zeros((N,len(AB))); v=np.lib.stride_tricks.sliding_window_view(x,2048)
    nf=min(maxf,(len(x)-3072)//N)
    for o in range(N): S[o]=st(mdct_frames(v[o::N][:nf],w),AB)
    return comb(S)
def job(a):
    b,t=a; p=f'ref/{b}.wav' if t=='ref' else f'enc/{b}@{t}.wav'
    x,sr=sf.read(p,dtype='int16',always_2d=True); x=x.astype(float)
    hp=np.diff(x[:,0],n=2); w=int(1.2*sr); e=[np.sum(hp[i:i+w]**2) for i in range(sr//4,len(hp)-w-sr//4,w//2)]
    i=sr//4+int(np.argmax(e))*(w//2); x=x[i:i+w]
    r={}
    for cn,c in (('L',x[:,0]),('S',(x[:,0]-x[:,1])/np.sqrt(2))):
        r['m'+cn]=mp3scan(c); r['k'+cn]=aacscan(c,kbd(2048,4)); r['s'+cn]=aacscan(c,sine(2048))
    return b,t,r
if __name__=='__main__':
    bs=['nineinchnails_ghosts_I_IV_1','OpenGoldbergVariations_0','pn037_0','SFIRE018_0','pmc038_1']
    ts=['ref','mp3-192','mp3-320','mp3-V0','aac-256','aacat-256']
    with Pool(8) as p:
        for b,t,r in p.imap(job,[(b,t) for b in bs for t in ts]):
            print(f'{b[:12]:12} {t:10}',' '.join(f'{k}:{v[1]:5.1f}({v[2]:3.1f})@{v[0]}' for k,v in r.items()),flush=True)
