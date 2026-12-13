#!/usr/bin/env bash
# release-create.sh — GitHub Release 创建 + 六资产上传通用版（间歇面重试，
# M65 续批通用化收口 + M66 六资产升格（+ISO）：逐版本 release-create-v0XXX.sh 复制件退役单文件承载
# ——版本号/标题双参位）
# 用法：GH_TOKEN=... V=v0.52.0 TITLE="..." sh scripts/release-create.sh
set -u
export GH_TOKEN="${GH_TOKEN:?}"
V="${V:?用法：GH_TOKEN=... V=v0.52.0 TITLE=\"...\" sh scripts/release-create.sh}"
TITLE="${TITLE:?TITLE 缺位——Release 标题（Lumina OS $V —— ...）}"
OS="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_ROOT="${LUMINA_BUILD_DIR:-$(dirname "$OS")/lumina-build}"
OUT="$BUILD_ROOT/artifacts/release-$V"
API=https://api.github.com/repos/BeiXiangGuMao/LuminaOS
UP=https://uploads.github.com/repos/BeiXiangGuMao/LuminaOS/releases

EXIST=$(curl -s -m 20 -H "Authorization: Bearer $GH_TOKEN" "$API/releases/tags/$V" \
  | python3 -c "import json,sys;d=json.load(sys.stdin);print(d.get('id',''))")
if [ -n "$EXIST" ]; then
  REL_ID="$EXIST"; echo "release exists id=$REL_ID"
else
  BODY=$(python3 -c "import json,sys;print(json.dumps(open(sys.argv[1]).read()))" "$OS/releases/RELEASE_NOTES-$V.md")
  REL_ID=$(curl -s -m 20 -X POST -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/json" \
    -d "{\"tag_name\":\"$V\",\"name\":$(python3 -c "import json,sys;print(json.dumps(sys.argv[1]))" "$TITLE"),\"body\":$BODY,\"draft\":false,\"prerelease\":false}" \
    "$API/releases" | python3 -c "import json,sys;d=json.load(sys.stdin);print(d.get('id',''))")
  [ -z "$REL_ID" ] && { echo "release create failed"; exit 1; }
  echo "release id=$REL_ID"
fi

for f in "artifacts.tar.gz" "src.tar.gz" "RELEASE_NOTES-$V.md" "SHA256SUMS" "lumina-os-image-$V.tar.gz" "lumina-os-$V.iso"; do
  ok=0
  for i in 1 2 3 4 5; do
    r=$(curl -s -m 180 -X POST -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/octet-stream" \
      --data-binary "@$OUT/$f" "$UP/$REL_ID/assets?name=$f" | python3 -c "import json,sys;d=json.load(sys.stdin);print(d.get('state',d.get('message','')))" 2>/dev/null)
    if [ "$r" = "uploaded" ]; then echo "[ok] $f"; ok=1; break; fi
    sleep 3
  done
  [ "$ok" = "1" ] || { echo "[fail] $f"; exit 1; }
done
echo "== release done: $V =="
