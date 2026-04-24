"""Find a character across common EU realms via the WCL API."""
import json, os, subprocess, sys
settings_path = os.path.join(os.environ["APPDATA"], "WCLHover", "wcl_checker_settings.json")
with open(settings_path, "r", encoding="utf-8") as f:
    s = json.load(f)
env = os.environ.copy()
env["WCL_ID"] = s.get("wcl_client_id") or ""
env["WCL_SECRET"] = s.get("wcl_client_secret") or ""
cmake_dir = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
env["PATH"] = r"C:\Users\tobiasgr\.cargo\bin;" + cmake_dir + ";" + env.get("PATH", "")
cwd = r"C:\Users\tobiasgr\Desktop\wcl_hover\rs\src-tauri"
cmd = [r"C:\Users\tobiasgr\.cargo\bin\cargo.exe", "run", "--quiet",
       "--example", "probe_find_char", "--", *sys.argv[1:]]
r = subprocess.run(cmd, cwd=cwd, env=env)
sys.exit(r.returncode)
