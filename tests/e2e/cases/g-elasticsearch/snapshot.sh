dpkg -s elasticsearch 2>&1 | grep -E "^(Package|Status)"
ls /etc/elasticsearch 2>&1 | sort | head
