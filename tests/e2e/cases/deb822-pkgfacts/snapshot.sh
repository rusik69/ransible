echo "sources-list-d:"
ls /etc/apt/sources.list.d/ 2>/dev/null | grep ransible || echo "(none)"
echo "keyrings:"
ls /etc/apt/keyrings/ 2>/dev/null | grep ransible || echo "(none)"
