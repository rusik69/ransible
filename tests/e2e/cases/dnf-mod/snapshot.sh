rpm -q tree jq nano wget bc zip 2>&1 | sed -E 's/-[0-9][^ ]*$//' | sort
