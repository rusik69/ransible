for f in /tmp/uri-out.txt /tmp/gu1.txt /tmp/gu2.txt /tmp/gu3.txt /tmp/gu4.txt /tmp/file.txt; do stat -c "%n %a %s" $f 2>&1; done
