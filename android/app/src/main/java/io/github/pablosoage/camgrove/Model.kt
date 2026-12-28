package io.github.pablosoage.camgrove

import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

// What Rust says (crates/core/src/api.rs), read from its JSON.

fun JSONArray.strings(): List<String> = (0 until length()).map { getString(it) }
fun JSONArray.objects(): List<JSONObject> = (0 until length()).map { getJSONObject(it) }
fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)
fun <T> JSONObject.each(read: (String, Any) -> T): List<T> = keys().asSequence().map { read(it, get(it)) }.toList()

/** The answer to something: its name and what it carries. */
class Answer(val kind: String, val value: Any?) {
    val problem: String? get() = if (kind == "problem") value as? String ?: "unknown" else null

    companion object {
        fun parse(json: String): Answer {
            if (!json.startsWith("{")) return Answer(json.trim('"'), null)
            val o = JSONObject(json)
            val kind = o.keys().next()
            return Answer(kind, o.get(kind).takeIf { it != JSONObject.NULL })
        }
    }
}

/** Something to ask, with what it carries. */
fun request(name: String, vararg with: Any): String = when (with.size) {
    0 -> JSONObject.quote(name)
    1 -> JSONObject().put(name, with[0]).toString()
    else -> JSONObject().put(name, JSONArray(with.toList())).toString()
}

/** Which cameras. */
sealed interface Target {
    data object All : Target
    data class Group(val name: String) : Target

    /** Those of a recorder. */
    data class Device(val id: String) : Target
    data class These(val cameras: List<String>) : Target

    fun json(): Any = when (this) {
        All -> "all"
        is Device -> JSONObject().put("device", id)
        is Group -> JSONObject().put("group", name)
        is These -> JSONObject().put("these", JSONArray(cameras))
    }

    companion object {
        fun parse(from: Any): Target = when {
            from !is JSONObject -> All
            from.has("device") -> Device(from.getString("device"))
            from.has("group") -> Group(from.getString("group"))
            else -> These(from.getJSONArray("these").strings())
        }
    }
}

object Actions {
    const val SIREN = "siren"
    const val SPOTLIGHT = "spotlight"
    const val EMAIL = "email"
    const val SIREN_ON_ALARM = "siren_on_alarm"
    const val RECORDING = "recording"
    const val PUSH = "push"
    const val PRIVACY = "privacy"
    const val BUZZER = "buzzer"
    const val FTP = "ftp"

    /** Those that stay on or off. */
    val SWITCHES = listOf(EMAIL, SIREN_ON_ALARM, RECORDING, PUSH, PRIVACY, BUZZER, FTP)
}

data class Device(
    val id: String,
    val name: String,
    val host: String,
    val model: String,
    val firmware: String,
    val problem: String?,
    val anywhere: Boolean,
    /** Whether it has the cameras of others. */
    val recorder: Boolean = false,
    /** The cameras that are not wanted here: their channels and their names. */
    val hidden: List<Pair<Int, String>> = emptyList(),
)

data class Camera(val id: String, val name: String, val online: Boolean) {
    val device: String get() = id.substringBeforeLast('/')
}

data class Step(val action: String, val on: Boolean, val to: Target) {
    fun json(): JSONObject = JSONObject().put("action", action).put("on", on).put("to", to.json())
}

data class Guard(
    val name: String,
    val on: Boolean,
    val cameras: Target,
    val seen: List<String>,
    /** Minutes of the day. */
    val hours: Pair<Int, Int>?,
    val actions: List<String>,
    val to: Target,
) {
    fun json(): JSONObject = JSONObject()
        .put("name", name).put("on", on).put("cameras", cameras.json()).put("seen", JSONArray(seen))
        .put("hours", hours?.let { JSONArray(listOf(it.first, it.second)) } ?: JSONObject.NULL)
        .put("actions", JSONArray(actions)).put("to", to.json())
}

data class Info(
    val devices: List<Device> = emptyList(),
    val cameras: List<Camera> = emptyList(),
    val groups: Map<String, List<String>> = emptyMap(),
    val leftOut: Map<String, List<String>> = emptyMap(),
    val modes: Map<String, List<Step>> = emptyMap(),
    val guards: List<Guard> = emptyList(),
    /** Whether there is a hub that takes the e-mails of the cameras. */
    val mail: Boolean = false,
) {
    fun name(camera: String): String = cameras.firstOrNull { it.id == camera }?.name ?: camera
    fun device(id: String): Device? = devices.firstOrNull { it.id == id }

    /** Those that are chosen at the start: with more than one device, also each recorder. */
    val targets: List<Pair<Target, String>>
        get() = devices.filter { it.recorder && devices.size > 1 }.map { Target.Device(it.id) to it.name } +
            groups.keys.map { Target.Group(it) to it }

    fun of(target: Target): List<Camera> = when (target) {
        Target.All -> cameras
        is Target.Device -> cameras.filter { it.device == target.id }
        is Target.Group -> cameras.filter { it.id in groups[target.name].orEmpty() }
        is Target.These -> cameras.filter { it.id in target.cameras }
    }

    companion object {
        fun parse(o: JSONObject) = Info(
            devices = o.getJSONArray("devices").objects().map {
                Device(
                    it.getString("id"), it.getString("name"), it.getString("host"), it.getString("model"),
                    it.getString("firmware"), it.text("problem"),
                    it.optBoolean("anywhere"), it.optBoolean("recorder"),
                    it.optJSONArray("hidden")?.let { all ->
                        (0 until all.length()).map { i -> all.getJSONArray(i).run { getInt(0) to getString(1) } }
                    }.orEmpty(),
                )
            },
            cameras = o.getJSONArray("cameras").objects().map {
                Camera(it.getString("id"), it.getString("name"), it.getBoolean("online"))
            },
            groups = o.getJSONObject("groups").each { k, v -> k to (v as JSONArray).strings() }.toMap(),
            leftOut = o.getJSONObject("left_out").each { k, v -> k to (v as JSONArray).strings() }.toMap(),
            modes = o.getJSONObject("modes").each { k, v ->
                k to (v as JSONArray).objects().map {
                    Step(it.getString("action"), it.getBoolean("on"), Target.parse(it.get("to")))
                }
            }.toMap(),
            guards = o.getJSONArray("guards").objects().map {
                Guard(
                    it.getString("name"), it.getBoolean("on"), Target.parse(it.get("cameras")),
                    it.getJSONArray("seen").strings(),
                    it.optJSONArray("hours")?.let { h -> h.getInt(0) to h.getInt(1) },
                    it.getJSONArray("actions").strings(), Target.parse(it.get("to")),
                )
            },
            mail = o.optBoolean("mail"),
        )
    }
}

data class Alert(val id: Long, val camera: String, val name: String, val seen: List<String>, val at: Long) {
    /** What matters most of what was seen. */
    val what: String get() = Seen.ORDER.firstOrNull { it in seen } ?: Seen.MOTION

    companion object {
        fun parse(o: JSONObject) = Alert(
            o.getLong("id"), o.getString("camera"), o.getString("name"), o.getJSONArray("seen").strings(), o.getLong("at"),
        )
    }
}

object Seen {
    const val VISITOR = "visitor"
    const val PEOPLE = "people"
    const val VEHICLE = "vehicle"
    const val ANIMAL = "dog_cat"
    const val FACE = "face"
    const val PACKAGE = "package"
    const val CRY = "cry"
    const val MOTION = "motion"
    const val OTHER = "other"

    /** The first ones matter more. */
    val ORDER = listOf(VISITOR, FACE, PEOPLE, PACKAGE, CRY, VEHICLE, ANIMAL, MOTION)

    /** What is always offered to choose from, as it is what cameras tell apart. */
    val MAIN = listOf(MOTION, PEOPLE, ANIMAL, VEHICLE)
}

data class Encoding(
    val width: Int,
    val height: Int,
    val fps: Int,
    val kbps: Int,
    val codec: String = "h264",
    val audio: Boolean = false,
) {
    fun json(): JSONObject = JSONObject().put("width", width).put("height", height).put("fps", fps).put("kbps", kbps)
        .put("codec", codec).put("audio", audio)

    companion object {
        fun parse(o: JSONObject) = Encoding(
            o.getInt("width"), o.getInt("height"), o.getInt("fps"), o.getInt("kbps"), o.getString("codec"),
            o.getBoolean("audio"),
        )
    }
}

/** A part of the picture, in thousandths of its width and of its height. */
data class Area(val x: Int, val y: Int, val width: Int, val height: Int) {
    /** Something smaller is a finger that moved a little. */
    val isSeen: Boolean get() = width >= 30 && height >= 30

    fun json(): JSONObject = JSONObject().put("x", x).put("y", y).put("width", width).put("height", height)

    companion object {
        fun parse(o: JSONObject) = Area(o.getInt("x"), o.getInt("y"), o.getInt("width"), o.getInt("height"))

        /** From one corner to the other, whichever they are, in parts of the picture. */
        fun between(x1: Float, y1: Float, x2: Float, y2: Float): Area {
            fun part(n: Float) = (n.coerceIn(0f, 1f) * 1000).roundToInt()
            val (left, right) = listOf(part(x1), part(x2)).sorted()
            val (top, bottom) = listOf(part(y1), part(y2)).sorted()
            return Area(left, top, right - left, bottom - top)
        }
    }
}

/** What a camera covers of its picture. */
data class Hidden(val on: Boolean, val most: Int, val areas: List<Area>) {
    fun json(): JSONObject = JSONObject().put("on", on).put("most", most).put("areas", JSONArray(areas.map { it.json() }))

    companion object {
        fun parse(o: JSONObject) = Hidden(o.getBoolean("on"), o.getInt("most"), o.getJSONArray("areas").objects().map(Area::parse))
    }
}

data class Setting(
    val id: String,
    val section: String,
    val page: String,
    val value: String,
    /** `on_off`, `range`, `choice`, `text`, `number` or `secret`. */
    val kind: String,
    val range: IntRange = 0..0,
    val choices: List<String> = emptyList(),
    /** Its section is changed as a whole, when somebody says so. */
    val together: Boolean = false,
) {
    companion object {
        fun parse(o: JSONObject): Setting {
            val kind = o.get("kind")
            val name = if (kind is JSONObject) kind.keys().next() else kind.toString()
            val with = (kind as? JSONObject)?.getJSONArray(name)
            return Setting(
                o.getString("id"), o.getString("section"), o.getString("page"), o.getString("value"), name,
                if (name == "range" || name == "number") with!!.getInt(0)..with.getInt(1) else 0..0,
                if (name == "choice") with!!.strings() else emptyList(),
                o.getBoolean("together"),
            )
        }
    }
}

/** What a view is doing. */
data class Playing(
    val playing: Boolean = false,
    val problem: String? = null,
    val undecodable: Boolean = false,
    val width: Int = 0,
    val height: Int = 0,
    val codec: String? = null,
    val fps: Double = 0.0,
    val kbps: Int = 0,
    val audio: Boolean = false,
    val at: Long = 0,
    val over: Boolean = false,
    val saving: Boolean = false,
) {
    companion object {
        fun parse(o: JSONObject): Playing {
            val m = o.getJSONObject("measured")
            return Playing(
                o.getBoolean("playing"), o.text("problem"), o.getBoolean("undecodable"),
                m.getInt("width"), m.getInt("height"), m.text("codec"), m.getDouble("fps"), m.getInt("kbps"),
                m.getBoolean("audio"), o.getLong("at"), o.getBoolean("over"), o.getBoolean("saving"),
            )
        }
    }
}
