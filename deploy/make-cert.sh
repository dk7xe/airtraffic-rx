#!/bin/sh
# Creates a self-signed certificate for the web map (cert.pem, key.pem) for this
# machine's host name and addresses. Run it in the project directory on the Pi,
# then restart the service. Run it again if the address changes.
set -eu
[ -e key.pem ] && { echo "key.pem exists already; remove cert.pem and key.pem first" >&2; exit 1; }

name=$(hostname)
san="DNS:$name,DNS:$name.local,DNS:localhost,IP:127.0.0.1"
for address in $(hostname -I); do
    san="$san,IP:$address"
done

umask 077 # the private key is readable by this user only
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -days 825 -keyout key.pem -out cert.pem -subj "/CN=$name" \
    -addext "subjectAltName=$san" \
    -addext "basicConstraints=critical,CA:FALSE" \
    -addext "extendedKeyUsage=serverAuth"
openssl x509 -in cert.pem -noout -enddate -fingerprint -sha256
