package org.gamewaffle.player;

import android.app.AlertDialog;
import android.content.res.Configuration;
import android.content.res.ColorStateList;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.RelativeLayout;
import java.io.File;
import org.libsdl.app.SDLActivity;

public final class PlayerActivity extends SDLActivity {
    private View gameSurface;
    private TouchPad pad;
    private Button menu;
    private boolean showPad = true;
    private boolean online;
    private boolean onlinePlaying;
    private boolean checkpointRequested;
    private int slot = 1;
    private AlertDialog pause;
    private static native boolean isOnlinePlaying();
    private static native int runtimeAbi();
    private static native void checkpointOfflineGame();
    private final Runnable updateLayout = this::layoutPad;
    private final Runnable updateOnline = new Runnable() {
        @Override public void run() {
            if (isFinishing() || isDestroyed()) return;
            boolean playing = isOnlinePlaying();
            if (playing != onlinePlaying) {
                onlinePlaying = playing;
                if (!playing) pad.release();
                layoutPad();
            }
            pad.postDelayed(this, 150);
        }
    };

    @Override public void loadLibraries() {
        super.loadLibraries();
        // This activity is one screen in the library, not the whole process.
        // Set the hint before any cartridge validation can exit the activity.
        nativeSetenv("SDL_ANDROID_ALLOW_RECREATE_ACTIVITY", "1");
    }

    @Override protected String[] getArguments() {
        File cartridge = cartridge();
        if (getIntent().getBooleanExtra("online", false)) {
            return getIntent().getBooleanExtra("cartridge", false)
                ? new String[]{"--online", cartridge.getAbsolutePath()} : new String[]{"--online"};
        }
        File active = new File(getFilesDir(), LibraryActivity.ACTIVE_GAME);
        return cartridge.equals(active) ? new String[]{active.getAbsolutePath()}
            : new String[]{cartridge.getAbsolutePath(), active.getAbsolutePath()};
    }

    private File cartridge() {
        if (getIntent().getBooleanExtra("online", false)) return new File(getCacheDir(), LibraryActivity.ONLINE_GAME);
        File active = new File(getFilesDir(), LibraryActivity.ACTIVE_GAME);
        if (getIntent().getBooleanExtra("cartridge", false)) {
            File staged = new File(getFilesDir(), LibraryActivity.STAGED_GAME);
            if (staged.isFile()) return staged;
            if (!active.isFile()) return new File(getCacheDir(), LibraryActivity.ACTIVE_GAME);
        }
        return active;
    }

    @Override protected void main() {
        int result = nativeRunMain(getMainSharedObject(), getMainFunction(), getArguments());
        if (result != 0) runOnUiThread(() -> { setResult(RESULT_FIRST_USER); finish(); });
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (mLayout == null) return;
        online = getIntent().getBooleanExtra("online", false);
        if (!online || getIntent().getBooleanExtra("cartridge", false)) {
            try (java.io.InputStream input = new java.io.FileInputStream(cartridge())) {
                if (CartridgeCard.read(input, false).runtimeAbi > runtimeAbi()) {
                    reportOpenError("Update GameWaffle Player to open this cartridge.");
                    return;
                }
            } catch (java.io.IOException error) {
                reportOpenError(error.getMessage());
                return;
            }
        }
        gameSurface = mLayout.getChildAt(0);
        gameSurface.setContentDescription("Game display");
        gameSurface.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        mLayout.setBackgroundColor(0xff14141e);
        mLayout.setOnApplyWindowInsetsListener((view, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets safe = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
            }
            return insets;
        });
        showPad = getSharedPreferences("player", MODE_PRIVATE).getBoolean("touch", true);
        pad = new TouchPad(this);
        pad.setId(View.generateViewId());
        menu = new Button(this);
        menu.setId(View.generateViewId());
        menu.setText("☰");
        menu.setTextColor(0xffedf0ff);
        menu.setBackgroundTintList(ColorStateList.valueOf(0xff36364b));
        menu.setContentDescription("Game menu");
        menu.setMinimumWidth(0);
        menu.setMinWidth(0);
        menu.setPadding(0, 0, 0, 0);
        menu.setOnClickListener(view -> openMenu());
        mLayout.addView(pad);
        mLayout.addView(menu);
        mLayout.addOnLayoutChangeListener((view, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
            if (right-left != oldRight-oldLeft || bottom-top != oldBottom-oldTop) {
                view.removeCallbacks(updateLayout);
                view.post(updateLayout);
            }
        });
        layoutPad();
        if (online) pad.post(updateOnline);
    }

    private void reportOpenError(String message) {
        setResult(RESULT_FIRST_USER, new android.content.Intent().putExtra("error", message));
        finish();
    }

    private void layoutPad() {
        if (pad == null || isFinishing()) return;
        if (online && !onlinePlaying) {
            pad.setVisibility(View.GONE);
            menu.setVisibility(View.GONE);
            gameSurface.setLayoutParams(new RelativeLayout.LayoutParams(-1, -1));
            return;
        }
        menu.setVisibility(View.VISIBLE);
        int width = mLayout.getWidth(), height = mLayout.getHeight();
        boolean portrait = width == 0 || height == 0
            ? getResources().getConfiguration().orientation == Configuration.ORIENTATION_PORTRAIT : height >= width;
        pad.setPortrait(portrait);
        pad.setVisibility(showPad ? View.VISIBLE : View.GONE);
        RelativeLayout.LayoutParams controls = new RelativeLayout.LayoutParams(-1,
            portrait ? Math.max(dp(136), Math.min(dp(242), height * 31 / 100)) : -1);
        controls.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        pad.setLayoutParams(controls);
        RelativeLayout.LayoutParams game = new RelativeLayout.LayoutParams(-1, -1);
        if (portrait) game.addRule(RelativeLayout.ABOVE, showPad ? pad.getId() : menu.getId());
        gameSurface.setLayoutParams(game);
        RelativeLayout.LayoutParams menuLayout = new RelativeLayout.LayoutParams(dp(56), dp(52));
        if (portrait) {
            menuLayout.addRule(RelativeLayout.CENTER_HORIZONTAL);
            if (showPad) {
                menuLayout.addRule(RelativeLayout.ALIGN_TOP, pad.getId());
                menuLayout.topMargin = dp(6);
            } else menuLayout.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        } else {
            menuLayout.addRule(RelativeLayout.ALIGN_PARENT_TOP);
            menuLayout.addRule(RelativeLayout.ALIGN_PARENT_END);
        }
        menu.setLayoutParams(menuLayout);
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }

    @Override public void onBackPressed() {
        if (online && !onlinePlaying) finish();
        else openMenu();
    }

    private void openMenu() {
        if (pad == null || pause != null || isFinishing()) return;
        pad.release();
        if (online) {
            pause = new AlertDialog.Builder(this).setTitle("Online game")
                .setItems(new String[]{showPad ? "Hide touch controls" : "Show touch controls"}, (dialog, index) -> {
                    showPad = !showPad;
                    getSharedPreferences("player", MODE_PRIVATE).edit().putBoolean("touch", showPad).apply();
                    layoutPad();
                })
                .setNeutralButton("Leave game", (dialog, index) -> finish())
                .setPositiveButton("Resume", (dialog, index) -> {}).create();
            pause.setOnDismissListener(dialog -> pause = null);
            pause.show();
            return;
        }
        pauseNativeThread();
        final String[] actions = {
            "Save to slot " + slot, "Load slot " + slot, "Change save slot", "Restart game",
            showPad ? "Hide touch controls" : "Show touch controls",
        };
        pause = new AlertDialog.Builder(this).setTitle("Game menu")
            .setNeutralButton("Game library", (dialog, index) -> finish())
            .setPositiveButton("Resume", (dialog, index) -> {})
            .setItems(actions, (dialog, index) -> {
                switch (index) {
                    case 0: press(KeyEvent.KEYCODE_F5); break;
                    case 1: press(KeyEvent.KEYCODE_F9); break;
                    case 2: press(KeyEvent.KEYCODE_F6); slot = slot % 3 + 1; break;
                    case 3: press(KeyEvent.KEYCODE_F2); break;
                    case 4:
                        showPad = !showPad;
                        getSharedPreferences("player", MODE_PRIVATE).edit().putBoolean("touch", showPad).apply();
                        layoutPad();
                        break;
                    default: break;
                }
            }).create();
        pause.setOnDismissListener(dialog -> {
            pause = null;
            if (!isFinishing()) resumeNativeThread();
        });
        pause.show();
        pause.getButton(AlertDialog.BUTTON_NEUTRAL).setAllCaps(false);
        pause.getButton(AlertDialog.BUTTON_POSITIVE).setAllCaps(false);
    }

    private static void press(int key) {
        onNativeKeyDown(key);
        onNativeKeyUp(key);
    }

    @Override protected void onPause() {
        if (pad != null) pad.release();
        checkpointBeforePause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        if (pad != null) pad.removeCallbacks(updateOnline);
        if (mLayout != null) mLayout.removeCallbacks(updateLayout);
        super.onDestroy();
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        if (focused) checkpointRequested = false;
        else {
            if (pad != null) pad.release();
            checkpointBeforePause();
        }
        super.onWindowFocusChanged(focused);
    }

    private void checkpointBeforePause() {
        if (!online && gameSurface != null && !checkpointRequested) {
            checkpointRequested = true;
            checkpointOfflineGame();
        }
    }
}
