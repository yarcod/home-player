# The homescreen's own cursor, a soft ring, as a desktop cursor theme, so the
# pointer keeps its look over an Android app or the screen's edges instead of
# turning into Plasma's arrow. One image under every name a window can ask for:
# on a TV there is nothing to resize or select.
{
  lib,
  runCommand,
  librsvg,
  xcursorgen,
}:
let
  # The same ring as `--cursor` in web/styles/app.scss; keep the two alike.
  ring = builtins.toFile "home-player-cursor.svg" ''
    <svg xmlns="http://www.w3.org/2000/svg" width="44" height="44">
      <circle cx="22" cy="22" r="15" fill="#fff9ec55" stroke="#fff9ec" stroke-width="4"/>
      <circle cx="22" cy="22" r="18" fill="none" stroke="#00000055" stroke-width="2"/>
    </svg>
  '';
  # 48 is the size the kiosk asks for; the others are there for a desktop
  # with another cursor size set.
  sizes = [
    24
    32
    48
    64
    96
  ];
  names = [
    "default"
    "left_ptr"
    "arrow"
    "top_left_arrow"
    "pointer"
    "hand"
    "hand1"
    "hand2"
    "pointing_hand"
    "text"
    "xterm"
    "ibeam"
    "vertical-text"
    "grab"
    "grabbing"
    "openhand"
    "closedhand"
    "fleur"
    "move"
    "all-scroll"
    "size_all"
    "wait"
    "watch"
    "progress"
    "left_ptr_watch"
    "half-busy"
    "help"
    "question_arrow"
    "whats_this"
    "context-menu"
    "crosshair"
    "cross"
    "cell"
    "plus"
    "copy"
    "alias"
    "link"
    "dnd-none"
    "dnd-move"
    "dnd-copy"
    "dnd-link"
    "no-drop"
    "not-allowed"
    "forbidden"
    "circle"
    "zoom-in"
    "zoom-out"
    "col-resize"
    "row-resize"
    "split_h"
    "split_v"
    "e-resize"
    "w-resize"
    "n-resize"
    "s-resize"
    "ne-resize"
    "nw-resize"
    "se-resize"
    "sw-resize"
    "ew-resize"
    "ns-resize"
    "nesw-resize"
    "nwse-resize"
    "size_hor"
    "size_ver"
    "size_bdiag"
    "size_fdiag"
    "sb_h_double_arrow"
    "sb_v_double_arrow"
    "left_side"
    "right_side"
    "top_side"
    "bottom_side"
    "top_left_corner"
    "top_right_corner"
    "bottom_left_corner"
    "bottom_right_corner"
  ];
in
runCommand "home-player-cursor"
  {
    nativeBuildInputs = [
      librsvg
      xcursorgen
    ];
    passthru.themeName = "HomePlayer";
  }
  ''
    dir=$out/share/icons/HomePlayer
    mkdir -p "$dir/cursors"
    ${lib.concatMapStrings (size: ''
      rsvg-convert -w ${toString size} -h ${toString size} ${ring} -o ${toString size}.png
      echo "${toString size} ${toString (size / 2)} ${toString (size / 2)} ${toString size}.png" >>cursor.cfg
    '') sizes}
    xcursorgen cursor.cfg "$dir/cursors/default"
    ${lib.concatMapStrings (name: ''
      ln -s default "$dir/cursors/${name}"
    '') (lib.remove "default" names)}
    cat >"$dir/index.theme" <<EOF
    [Icon Theme]
    Name=Home Player
    Comment=The homescreen's ring, everywhere
    EOF
  ''
