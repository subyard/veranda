#!/usr/bin/env python3
"""Yard RPC driver, one session.
q.py [-Y YARD] read METHOD [JSON-PARAMS]            print the result
q.py [-Y YARD] plan|run COMMAND [ARG...]            exact plan; run also confirms and executes
--save DIR/NAME   keep the result of read / the plan / the final response as a file
--protected FILE  `rpc --protected-input` with these bytes; --at-ready close|kill|wait: what to do instead of sending
--via CMD         transport prefix
"""
import argparse, json, os, shlex, struct, subprocess, sys, time

HOME = os.path.expanduser("~")
p = argparse.ArgumentParser()
p.add_argument("-Y", dest="yard")
p.add_argument("--save")
p.add_argument("--protected")
p.add_argument("--at-ready", choices=["close", "kill", "wait"])
p.add_argument("--after-bytes", choices=["close", "kill"])
p.add_argument("--via", default="")
p.add_argument("--steps", action="store_true")
p.add_argument("--env", action="append", default=[])
p.add_argument("action", choices=["read", "plan", "run"])
p.add_argument("words", nargs=argparse.REMAINDER)
a = p.parse_args()
yard = [HOME + "/.local/bin/yard"] + (["-Y", a.yard] if a.yard else [])
mode = "--protected-input" if a.protected else "--stdio"
env = dict(os.environ, SUDO_ASKPASS=HOME + "/t/helper.sh", **dict(e.split("=", 1) for e in a.env))
child = subprocess.Popen(shlex.split(a.via) + yard + ["rpc", mode], stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=open(HOME + "/t/stderr.log", "ab"), env=env)
start = time.monotonic()


def say(text):
    print(f"[{time.monotonic() - start:7.2f}] {text}", flush=True)


def send(**frame):
    body = json.dumps({"version": 1, "type": "request", **frame}).encode()
    child.stdin.write(struct.pack(">I", len(body)) + body)
    child.stdin.flush()


def frame():
    head = child.stdout.read(4)
    if len(head) < 4:
        say(f"stream closed, exit {child.wait()}")
        sys.exit(4)
    return json.loads(child.stdout.read(struct.unpack(">I", head)[0]))


def answer(ident):
    while True:
        f = frame()
        if f["type"] == "event":
            say("event " + f["event"] + " " + json.dumps(f.get("data"))[:300])
            if f["event"] == "input.ready":
                value = open(a.protected, "rb").read()
                if a.at_ready == "close":
                    child.stdin.close()
                    say("input closed, nothing sent")
                elif a.at_ready == "kill":
                    child.kill()
                    say("killed, nothing sent")
                elif a.at_ready is None:
                    child.stdin.write(value)
                    child.stdin.flush()
                    say(f"sent {len(value)} raw bytes")
                    if a.after_bytes == "close":
                        child.stdin.close()
                        say("input closed after the bytes")
                    elif a.after_bytes == "kill":
                        child.kill()
                        say("killed after the bytes")
            continue
        if f["id"] == ident:
            return f


def keep(name, value):
    if a.save:
        with open(a.save + name + ".json", "w") as out:
            json.dump(value, out, indent=1)


if a.action == "read":
    send(id="n", method="rpc.negotiate", params={})
    answer("n")
    params = json.loads(a.words[1]) if len(a.words) > 1 else {}
    send(id="r", method=a.words[0], params=params)
    f = answer("r")
    keep("", f)
    print(json.dumps(f.get("result", {"ERROR": f.get("error")})))
else:
    if not a.protected:
        send(id="n", method="rpc.negotiate", params={})
        answer("n")
    send(id="p", operationId="op-1", method="operation.plan",
         params={"command": a.words[0], "arguments": a.words[1:], "exact": True, "stepSchema": 1})
    f = answer("p")
    keep("-plan" if a.action == "run" else "", f)
    if "error" in f:
        say("PLAN ERROR " + json.dumps(f["error"]))
        sys.exit(1)
    r = f["result"]
    plan = r["plan"]
    say(f"plan confirmation={plan['confirmation']} effect={plan.get('effect')} target={plan.get('target')} "
        f"privilege={json.dumps(plan.get('privilege'))} input={r.get('input')} output={r.get('output')}")
    print("  keys:", sorted(plan), "summary:", plan.get("summary"))
    for c in plan.get("consequences") or []:
        print("  consequence:", c)
    for s in plan["steps"]:
        if a.steps or s["decision"] != "skip":
            print(f"    {s['decision']:10} {s['id']} [{s['target']}]: {s['observed']} -> {s['desired']}"
                  + (f" | {s['consequence']}" if s.get("consequence") else ""))
    if a.action == "run":
        params = {"confirmed": True, "digest": r["digest"]}
        if a.protected:
            params["inputBytes"] = len(open(a.protected, "rb").read())
        send(id="x", operationId="op-1", method="operation.execute", params=params)
        f = answer("x")
        keep("-final", f)
        say("FINAL " + json.dumps(f.get("error") and {"ERROR": f["error"]} or f.get("result"))[:1800])
if not child.stdin.closed:
    child.stdin.close()
try:
    say(f"session exit {child.wait(30)}")
except subprocess.TimeoutExpired:
    child.kill()
    say("session still ran after 30 s")
