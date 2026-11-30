#!/bin/sh
# Disposable repair principal. Only the public failed gate and the two offline
# selector names cross stdin/stdout. The signing key and project stay on host.
set -eu
: "${KBD_UAR_PROPOSER_IMAGE:?specify a locally cached Python 3 image by digest}"
case "$KBD_UAR_PROPOSER_IMAGE" in sha256:*) ;; *) exit 2 ;; esac
exec docker run --rm -i --pull=never --network none --read-only --cap-drop ALL \
  --security-opt no-new-privileges --user 65534:65534 --entrypoint /usr/local/bin/python3 \
  "$KBD_UAR_PROPOSER_IMAGE" -IB -c '
import json, os, re, sys
request = json.load(sys.stdin)
gate = request["failedControlGateId"]
if (os.getuid() != request["expectedRepairUid"] or request["scenarioId"] != "CHAT-001"
    or request["previousSelector"] != "b4" or request["proposedSelector"] != "b5"
    or not re.fullmatch("[0-9a-f]{64}", gate)):
    sys.exit("expected the CHAT-001 failed control and its scoped offline replacement")
print(json.dumps(dict(scenarioId="CHAT-001", failedControlGateId=gate,
                      selector="b5", repairUid=os.getuid())))
'
