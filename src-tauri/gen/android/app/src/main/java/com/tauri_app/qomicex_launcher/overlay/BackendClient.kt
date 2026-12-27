package com.tauri_app.qomicex_launcher.overlay

import android.content.Context
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

data class BackendEndpoint(val baseUrl: String, val token: String)

/** 读取 Rust 移动端内嵌后端写入的端点，并调用本机 connector 管理接口。 */
object BackendClient {
    private const val ENDPOINT_FILE = "backend_endpoint.json"
    private const val TIMEOUT_MS = 4000

    fun getStatus(context: Context): JSONObject = request(context, "GET", "/api/connector/status")

    fun hostPort(context: Context, port: Int): JSONObject =
        request(context, "POST", "/api/connector/host/port", JSONObject().put("port", port), 120_000)

    fun join(context: Context, code: String): JSONObject =
        request(context, "POST", "/api/connector/join", JSONObject().put("code", code), 120_000)

    fun leave(context: Context): JSONObject = request(context, "POST", "/api/connector/leave", JSONObject())

    fun kick(context: Context, machineId: String): JSONObject =
        request(context, "POST", "/api/connector/kick", JSONObject().put("machineId", machineId))

    private fun request(
        context: Context,
        method: String,
        path: String,
        body: JSONObject? = null,
        timeout: Int = TIMEOUT_MS,
    ): JSONObject {
        val endpoint = readEndpoint(context)
            ?: throw IOException("未获取到本地后端端点，请返回启动器重新进入")
        val connection = (URL(endpoint.baseUrl + path).openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = TIMEOUT_MS
            readTimeout = timeout
            useCaches = false
            setRequestProperty("X-QML-Token", endpoint.token)
            setRequestProperty("Accept", "application/json")
            if (body != null) {
                doOutput = true
                setRequestProperty("Content-Type", "application/json; charset=utf-8")
            }
        }
        try {
            if (body != null) {
                connection.outputStream.use { output ->
                    output.write(body.toString().toByteArray(Charsets.UTF_8))
                }
            }
            val code = connection.responseCode
            val stream = if (code in 200..299) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }.orEmpty()
            val json = if (text.isBlank()) JSONObject() else JSONObject(text)
            if (code !in 200..299) {
                val message = json.optString("message").ifBlank { "HTTP $code" }
                throw IOException(message)
            }
            return json
        } finally {
            connection.disconnect()
        }
    }

    private fun readEndpoint(context: Context): BackendEndpoint? {
        val file = File(context.applicationContext.applicationInfo.dataDir, ENDPOINT_FILE)
        if (!file.isFile) return null
        return try {
            val json = JSONObject(file.readText(Charsets.UTF_8))
            val baseUrl = json.optString("baseUrl").trimEnd('/')
            val token = json.optString("token")
            if (baseUrl.isEmpty() || token.isEmpty()) null else BackendEndpoint(baseUrl, token)
        } catch (_: Exception) {
            null
        }
    }
}
