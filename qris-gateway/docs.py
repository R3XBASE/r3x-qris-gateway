# Python: README.md -> web/docs.html (pip install markdown). Run after editing the README.
import markdown
body = markdown.markdown(open("README.md", encoding="utf-8").read(), extensions=["tables", "fenced_code"])
css = ":root{color-scheme:light dark}body{font:15px/1.55 system-ui,sans-serif;max-width:760px;margin:auto;padding:16px;overflow-wrap:anywhere}pre{overflow-x:auto;padding:12px;border:1px solid #8886;border-radius:8px;overflow-wrap:normal}table{border-collapse:collapse;display:block;overflow-x:auto}td,th{border:1px solid #8886;padding:6px 8px;text-align:left}"
open("web/docs.html", "w", encoding="utf-8").write(f'<!doctype html><html lang="id"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Dokumentasi R3X QRIS</title><style>{css}</style><a href="/">Dashboard</a>{body}</html>')
