from PIL import Image
import sys
S=sys.argv[1].rstrip('/')+'/'  # folder with the audit captures
def c(o,f,box=None,w=1600,q=84):
    i=Image.open(S+f+'.png').convert('RGB')
    if box:i=i.crop(box)
    if i.width>w:i=i.resize((w,round(i.height*w/i.width)),Image.LANCZOS)
    i.save(f'img/{o}.webp',quality=q,method=6);print(o,i.size)
app=(0,36,1920,1080)
c('app-player','appliance-06-player-capa',app);c('app-vu','appliance-07-player-vu',app);c('app-home','appliance-01-inicio',app)
c('app-lyrics','appliance-10-player-letras',app);c('app-tech','appliance-09-player-tecnico',app);c('app-spectrum','appliance-08-player-espectro',app)
c('np-audiophile','desktop-80-now-playing-audiophile',app);c('np-psycho','desktop-81-now-playing-psycho-aurora',app)
c('np-sleeve','desktop-84-now-playing-sleeve',app);c('np-poster','desktop-85-now-playing-poster',app);c('np-lyrics','desktop-86-now-playing-lyrics',app)
c('wall','desktop-10-local-grade',(458,262,1920,960));c('search','desktop-30-busca',app);c('album','desktop-20-album',(0,36,1920,830));c('desk','desktop-10-local-grade',app,1100)
c('sessions','desktop-35-sessoes',(240,220,1900,950));c('ab','desktop-37-comparar-ab',(250,484,1895,965))
c('path','desktop-80-now-playing-audiophile',(246,906,1897,1064));c('phones','desktop-53-meus-fones-ajuste',(462,155,1682,862))
c('eq','desktop-50-equalizador',(464,312,1682,805));c('themes','desktop-61-preferencias-aparencia-temas',(612,310,1516,832))
c('smart','desktop-41-playlist-inteligente',app);c('collection','desktop-43-colecao',(240,36,1478,420));c('backup','desktop-65-preferencias-backup',(612,240,1530,740))
c('activity','desktop-38-recentes',(250,170,1890,665))
for n,f in zip(range(10),['80-now-playing-audiophile']+[f'{k}-visualizador' for k in range(91,100)]): c(f'm{n}','desktop-'+f,(1050,402,1828,628),720)
for o,f in (('ph-player','10-player'),('ph-home','01-inicio'),('ph-album','04-album'),('ph-queue','11-fila'),('ph-display','15-tela-do-appliance'),('ph-eq','13-equalizador'),('ph-pair','00-pair')): c(o,'remote-celular-'+f,None,640)
c('tab-player','remote-tablet-08-player',None,900);c('tab-col','remote-tablet-01-colecao',None,900)
