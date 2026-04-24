"""Drive crate::wcl_api::fetch_via_api directly to smoke-test raid path."""
import json, os, subprocess, sys
settings_path = os.path.join(os.environ["APPDATA"], "WCLHover", "wcl_checker_settings.json")
with open(settings_path, "r", encoding="utf-8") as f:
    s = json.load(f)
cid = s.get("wcl_client_id") or ""
sec = s.get("wcl_client_secret") or ""
if not cid or not sec:
    print("missing creds in settings json", file=sys.stderr); sys.exit(2)
env = os.environ.copy()
env["WCL_ID"] = cid
env["WCL_SECRET"] = sec
cmake_dir = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
env["PATH"] = r"C:\Users\tobiasgr\.cargo\bin;" + cmake_dir + ";" + env.get("PATH", "")
cwd = r"C:\Users\tobiasgr\Desktop\wcl_hover\rs\src-tauri"
cmd = [r"C:\Users\tobiasgr\.cargo\bin\cargo.exe", "run", "--quiet",
       "--example", "api_fetch", "--",
       *(sys.argv[1:] or ["eu", "twisting-nether", "tàrzán", "raid"])]
r = subprocess.run(cmd, cwd=cwd, env=env)
sys.exit(r.returncode)
