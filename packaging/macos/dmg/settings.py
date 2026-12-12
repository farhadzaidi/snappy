# The disk image's layout, for dmgbuild, which tools/release/macos.sh runs with
#   -D app=<Snappy.app> -D background=<background.tiff> -D icon=<snappy.icns>
# dmgbuild writes the Finder window's settings into the image itself, without driving Finder.
# The window's size and the icons' places are the ones packaging/branding/generate.py draws
# the background for.

import os.path

app = defines["app"]  # noqa: F821, dmgbuild provides `defines`
app_name = os.path.basename(app)

format = "UDZO"
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["icon"]  # noqa: F821

background = defines["background"]  # noqa: F821
# The background's 640 x 360 points, below a 28-point title bar.
window_rect = ((200, 120), (640, 360 + 28))
default_view = "icon-view"
show_toolbar = False
show_sidebar = False
show_status_bar = False
show_tab_view = False
show_pathbar = False

icon_size = 128
text_size = 13
icon_locations = {
    app_name: (170, 165),
    "Applications": (470, 165),
}
