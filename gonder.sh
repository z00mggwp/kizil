cd /tmp/deneme; rsync -a --delete --exclude 'target*' /home/claude/kizil-motor/ motor/; [ -n "$TEST" ] && touch motor/testle || rm -f motor/testle
git add -A; git -c user.name=Ozispro -c user.email=99733885+Ozispro@users.noreply.github.com commit -q -m "Windows denemesi" -m "Co-authored-by: Claude <noreply@anthropic.com>"; git push -q -f origin deneme 2>&1 | tail -3; git rev-parse --short HEAD
