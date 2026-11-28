dpkg -l | awk "/logstash/ {print \$2}" | sort
ls /etc/logstash 2>&1 | sort | head
