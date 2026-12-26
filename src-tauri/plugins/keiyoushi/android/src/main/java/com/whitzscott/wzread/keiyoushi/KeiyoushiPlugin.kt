package com.whitzscott.wzread.keiyoushi

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@TauriPlugin
class KeiyoushiPlugin(private val activity: Activity) : Plugin(activity) {

  private fun unsupported(invoke: Invoke, command: String) {
    val data = JSObject()
    data.put("success", false)
    data.put("error", "Keiyoushi extensions are not supported on Android yet ($command)")
    invoke.resolve(data)
  }

  @Command
  fun installExtension(invoke: Invoke) {
    unsupported(invoke, "installExtension")
  }

  @Command
  fun uninstallExtension(invoke: Invoke) {
    unsupported(invoke, "uninstallExtension")
  }

  @Command
  fun listSources(invoke: Invoke) {
    unsupported(invoke, "listSources")
  }

  @Command
  fun browse(invoke: Invoke) {
    unsupported(invoke, "browse")
  }

  @Command
  fun mangaUpdate(invoke: Invoke) {
    unsupported(invoke, "mangaUpdate")
  }

  @Command
  fun pageList(invoke: Invoke) {
    unsupported(invoke, "pageList")
  }

  @Command
  fun image(invoke: Invoke) {
    unsupported(invoke, "image")
  }
}
