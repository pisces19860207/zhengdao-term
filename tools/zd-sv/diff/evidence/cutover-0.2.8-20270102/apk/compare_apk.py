import hashlib, zipfile, os, sys

out = "D:/zd-wt/evidence-cutover"
A = "D:/zd-wt/wt-zd-vseat-release-20270102/app/build/outputs/apk/release/app-release.apk"
B = "C:/Users/guoli/AndroidStudioProjects/wt-zd-vseat-rustify-cutover/app/build/outputs/apk/release/app-release.apk"
for tag, p in (("0.2.8", A), ("E4v5B", B)):
    d = open(p, "rb").read()
    print(tag, len(d), hashlib.sha256(d).hexdigest())
za, zb = zipfile.ZipFile(A), zipfile.ZipFile(B)
na, nb = set(za.namelist()), set(zb.namelist())
print("only_in_028", sorted(na - nb))
print("only_in_B", sorted(nb - na))
diff = []
for n in sorted(na & nb):
    ha, hb = hashlib.sha256(za.read(n)).hexdigest(), hashlib.sha256(zb.read(n)).hexdigest()
    if ha != hb:
        diff.append((n, len(za.read(n)), ha, hb))
print("changed_entries", len(diff))
for n, ln, ha, hb in diff:
    print("DIFF", n, ln, ha[:16], hb[:16])
with open(out + "/apk_0.2.8_entries.sha256", "w", encoding="utf-8", newline="\n") as f:
    for n in sorted(na):
        f.write("%s  %s\n" % (hashlib.sha256(za.read(n)).hexdigest(), n))
with open(out + "/apk_E4v5B_entries.sha256", "w", encoding="utf-8", newline="\n") as f:
    for n in sorted(nb):
        f.write("%s  %s\n" % (hashlib.sha256(zb.read(n)).hexdigest(), n))
