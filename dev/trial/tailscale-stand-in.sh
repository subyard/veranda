#!/bin/sh
# A stand-in of the trial for the tailscale command on a disposable runner. It is not Tailscale and reaches
# nothing: it names one address that a dummy interface of the runner has.
case "$1" in
  ip) echo 100.101.102.103 ;;
  status) echo '{"Version":"1.0.0","BackendState":"Running","Self":{"DNSName":"apps-trial.tail.test.","TailscaleIPs":["100.101.102.103"],"Online":true},"Peer":{}}' ;;
  *) exit 1 ;;
esac
