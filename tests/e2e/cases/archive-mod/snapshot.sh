cd /srv && for f in a.tar.gz b.tar.bz2 c.tar.xz d.zip e.tar.gz f.tgz rm1.gz; do [ -f $f ] && echo "$f $(file -b $f | cut -c1-20)"; done
for d in out1 out2 out3 out4 out5; do echo "== $d"; (cd $d 2>/dev/null && find . -type f | sort); done
ls /srv/rm1.txt 2>&1 | head -1
tar tzf /srv/e.tar.gz | sort; tar tzf /srv/f.tgz | sort
