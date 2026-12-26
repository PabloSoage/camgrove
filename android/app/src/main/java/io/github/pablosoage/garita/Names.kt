package io.github.pablosoage.garita

/** The words of Rust, in the language of the phone. */
object Names {
    private val SETTINGS = mapOf(
        "bright" to R.string.set_bright,
        "contrast" to R.string.set_contrast,
        "saturation" to R.string.set_saturation,
        "hue" to R.string.set_hue,
        "sharpen" to R.string.set_sharpen,
        "day_night" to R.string.set_day_night,
        "day_night_threshold" to R.string.set_day_night_threshold,
        "exposure" to R.string.set_exposure,
        "hdr" to R.string.set_hdr,
        "name" to R.string.set_name,
        "show_name" to R.string.set_show_name,
        "show_time" to R.string.set_show_time,
        "privacy_mask" to R.string.set_privacy_mask,
        "infrared" to R.string.set_infrared,
        "infrared_brightness" to R.string.set_infrared_brightness,
        "status_led" to R.string.set_status_led,
        "bell_led" to R.string.set_bell_led,
        "spotlight_brightness" to R.string.set_spotlight_brightness,
        "spotlight_alarm_seconds" to R.string.set_spotlight_alarm_seconds,
        "record_sound" to R.string.set_record_sound,
        "volume" to R.string.set_volume,
        "talk_volume" to R.string.set_talk_volume,
        "bell_volume" to R.string.set_bell_volume,
        "bell_loudspeaker" to R.string.set_bell_loudspeaker,
        "warning_before_siren" to R.string.set_warning_before_siren,
        "motion_sensitivity" to R.string.set_motion_sensitivity,
        "infrared_sensor" to R.string.set_infrared_sensor,
        "infrared_sensor_sensitivity" to R.string.set_infrared_sensor_sensitivity,
        "fewer_false_alarms" to R.string.set_fewer_false_alarms,
        "cry_sensitivity" to R.string.set_cry_sensitivity,
        "people_sensitivity" to R.string.set_people_sensitivity,
        "people_seconds" to R.string.set_people_seconds,
        "vehicle_sensitivity" to R.string.set_vehicle_sensitivity,
        "vehicle_seconds" to R.string.set_vehicle_seconds,
        "animal_sensitivity" to R.string.set_animal_sensitivity,
        "animal_seconds" to R.string.set_animal_seconds,
        "face_sensitivity" to R.string.set_face_sensitivity,
        "face_seconds" to R.string.set_face_seconds,
        "package_sensitivity" to R.string.set_package_sensitivity,
        "package_seconds" to R.string.set_package_seconds,
        "tracking" to R.string.set_tracking,
        "tracking_back_after_lost" to R.string.set_tracking_back_after_lost,
        "tracking_back_after_still" to R.string.set_tracking_back_after_still,
        "recording_after_seconds" to R.string.set_recording_after_seconds,
        "recording_file_minutes" to R.string.set_recording_file_minutes,
        "overwrite" to R.string.set_overwrite,
    )
    private val CHOICES = mapOf(
        "auto" to R.string.choice_auto,
        "color" to R.string.choice_color,
        "blackAndWhite" to R.string.choice_black,
        "open" to R.string.choice_open,
        "close" to R.string.choice_close,
        "keepOff" to R.string.choice_close,
        "manual" to R.string.choice_manual,
        "lownoise" to R.string.choice_low_noise,
        "anti-smearing" to R.string.choice_no_blur,
    )

    fun setting(id: String): Int = SETTINGS[id] ?: R.string.settings
    fun choice(value: String): Int? = CHOICES[value]

    fun section(name: String): Int = when (name) {
        "image" -> R.string.section_image
        "light" -> R.string.section_light
        "sound" -> R.string.section_sound
        "detection" -> R.string.section_detection
        "tracking" -> R.string.section_tracking
        "recording" -> R.string.section_recording
        else -> R.string.settings
    }

    fun action(name: String): Int = when (name) {
        Actions.SIREN -> R.string.action_siren
        Actions.SPOTLIGHT -> R.string.action_spotlight
        Actions.EMAIL -> R.string.action_email
        Actions.SIREN_ON_ALARM -> R.string.action_siren_on_alarm
        Actions.RECORDING -> R.string.action_recording
        else -> R.string.action_push
    }

    fun seen(what: String): Int = when (what) {
        Seen.PEOPLE -> R.string.seen_people
        Seen.VEHICLE -> R.string.seen_vehicle
        Seen.ANIMAL -> R.string.seen_animal
        Seen.VISITOR -> R.string.seen_visitor
        Seen.FACE -> R.string.seen_face
        Seen.PACKAGE -> R.string.seen_package
        Seen.CRY -> R.string.seen_cry
        else -> R.string.seen_motion
    }

    fun problem(name: String): Int = when (name) {
        "unreachable" -> R.string.problem_unreachable
        "login" -> R.string.problem_login
        "account_device" -> R.string.problem_account
        "unsupported" -> R.string.problem_unsupported
        "refused" -> R.string.problem_refused
        "not_paired" -> R.string.problem_not_paired
        "wrong_hub" -> R.string.problem_wrong_hub
        "version" -> R.string.problem_version
        "storage" -> R.string.problem_storage
        else -> R.string.problem_unknown
    }
}
