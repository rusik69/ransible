dpkg -l | awk "/rabbitmq/ {print \$2}" | sort
ls /etc/rabbitmq 2>&1 | sort | head
