import random
random.seed(1); d='files/'
r=lambda n:open(d+n,'rb').read()
def w(n,b): open(d+n,'wb').write(b)
def hurt(b,n,lo):
    b=bytearray(b)
    for _ in range(n):
        i=random.randrange(lo,len(b))
        for k in range(min(random.randrange(1,64),len(b)-i)): b[i+k]=random.randrange(256)
    return bytes(b)
a=r('h264-1080p30.mp4'); w('bad-half.mp4',a[:len(a)//2]); w('bad-bits.mp4',hurt(a,300,200000)); w('bad-bits.avi',hurt(r('xvid.avi'),200,20000)); w('bad-bits.ts',hurt(r('mpeg2.ts'),300,1000)); w('bad-noise.mp4',bytes(random.randrange(256) for _ in range(300000))); w('bad-empty.mp4',b'')
