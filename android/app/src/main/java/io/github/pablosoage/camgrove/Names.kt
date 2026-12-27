package io.github.pablosoage.camgrove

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
        "spotlight_mode" to R.string.set_spotlight_mode,
        "spotlight_alarm" to R.string.set_spotlight_alarm,
        "spotlight_alarm_mode" to R.string.set_spotlight_alarm_mode,
        "spotlight_alarm_brightness" to R.string.set_spotlight_alarm_brightness,
        "spotlight_warmth" to R.string.set_spotlight_warmth,
        "pre_recording" to R.string.set_pre_recording,
        "pre_recording_seconds" to R.string.set_pre_recording_seconds,
        "pre_recording_battery" to R.string.set_pre_recording_battery,
        "ftp" to R.string.set_ftp,
        "battery_mode" to R.string.set_battery_mode,
        "rtsp" to R.string.set_rtsp,
        "onvif" to R.string.set_onvif,
        "rtmp" to R.string.set_rtmp,
        "http" to R.string.set_http,
        "https" to R.string.set_https,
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
        "0" to R.string.choice_0,
        "1" to R.string.choice_1,
        "2" to R.string.choice_2,
        "3" to R.string.choice_3,
        "4" to R.string.choice_4,
        "5" to R.string.choice_5,
        "keepOn" to R.string.choice_keepOn,
        "flicker" to R.string.choice_flicker,
        "balancedMoniteringMode" to R.string.choice_balancedMoniteringMode,
        "optimizedMoniteringMode" to R.string.choice_optimizedMoniteringMode,
        "AIDelayMode" to R.string.choice_AIDelayMode,
        "preRecordMode" to R.string.choice_preRecordMode,
        "lowFpsRecordMode" to R.string.choice_lowFpsRecordMode,
        "diyMode" to R.string.choice_diyMode,
    )
    private val DOCUMENTS = mapOf(
        "email" to R.string.doc_email,
        "mail_server" to R.string.doc_mail_server,
        "push" to R.string.doc_push,
        "push_options" to R.string.doc_push_options,
        "siren_on_alarm" to R.string.doc_siren_on_alarm,
        "buzzer" to R.string.doc_buzzer,
        "recording" to R.string.doc_recording,
        "recording_options" to R.string.doc_recording_options,
        "event_recording" to R.string.doc_event_recording,
        "pre_recording" to R.string.doc_pre_recording,
        "photo_series" to R.string.doc_photo_series,
        "timelapse" to R.string.doc_timelapse,
        "motion_timelapse" to R.string.doc_motion_timelapse,
        "ftp_server" to R.string.doc_ftp_server,
        "ftp" to R.string.doc_ftp,
        "nas_share" to R.string.doc_nas_share,
        "cloud" to R.string.doc_cloud,
        "third_party_cloud" to R.string.doc_third_party_cloud,
        "quality" to R.string.doc_quality,
        "image" to R.string.doc_image,
        "better_detection" to R.string.doc_better_detection,
        "less_noise" to R.string.doc_less_noise,
        "fisheye" to R.string.doc_fisheye,
        "focus" to R.string.doc_focus,
        "text_in_video" to R.string.doc_text_in_video,
        "privacy_zones" to R.string.doc_privacy_zones,
        "lights" to R.string.doc_lights,
        "spotlight" to R.string.doc_spotlight,
        "infrared_directions" to R.string.doc_infrared_directions,
        "sound" to R.string.doc_sound,
        "auto_reply" to R.string.doc_auto_reply,
        "motion" to R.string.doc_motion,
        "infrared_sensor" to R.string.doc_infrared_sensor,
        "camera_hidden" to R.string.doc_camera_hidden,
        "video_lost" to R.string.doc_video_lost,
        "tracking" to R.string.doc_tracking,
        "tracking_schedule" to R.string.doc_tracking_schedule,
        "phone_tracking" to R.string.doc_phone_tracking,
        "turn_limits" to R.string.doc_turn_limits,
        "patrols" to R.string.doc_patrols,
        "crossline" to R.string.doc_crossline,
        "intrusion" to R.string.doc_intrusion,
        "loitering" to R.string.doc_loitering,
        "left_object" to R.string.doc_left_object,
        "taken_object" to R.string.doc_taken_object,
        "other_objects" to R.string.doc_other_objects,
        "alarm_scene" to R.string.doc_alarm_scene,
        "battery_mode" to R.string.doc_battery_mode,
        "powered_mode" to R.string.doc_powered_mode,
        "power" to R.string.doc_power,
        "power_output" to R.string.doc_power_output,
        "wake_log" to R.string.doc_wake_log,
        "gps" to R.string.doc_gps,
        "webhook" to R.string.doc_webhook,
        "clock" to R.string.doc_clock,
        "clock_server" to R.string.doc_clock_server,
        "summer_time" to R.string.doc_summer_time,
        "automatic_updates" to R.string.doc_automatic_updates,
        "login_at_start" to R.string.doc_login_at_start,
        "wifi" to R.string.doc_wifi,
        "network" to R.string.doc_network,
        "domain_name" to R.string.doc_domain_name,
        "router_ports" to R.string.doc_router_ports,
        "ports" to R.string.doc_ports,
    )

    fun setting(id: String): Int = SETTINGS[id] ?: R.string.settings
    fun choice(value: String): Int? = CHOICES[value]

    fun document(name: String): Int = DOCUMENTS[name] ?: R.string.advanced

    fun section(name: String): Int = when (name) {
        "image" -> R.string.section_image
        "light" -> R.string.section_light
        "sound" -> R.string.section_sound
        "detection" -> R.string.section_detection
        "tracking" -> R.string.section_tracking
        "recording" -> R.string.section_recording
        "battery" -> R.string.section_battery
        "access" -> R.string.section_access
        else -> R.string.settings
    }

    fun action(name: String): Int = when (name) {
        Actions.SIREN -> R.string.action_siren
        Actions.SPOTLIGHT -> R.string.action_spotlight
        Actions.EMAIL -> R.string.action_email
        Actions.SIREN_ON_ALARM -> R.string.action_siren_on_alarm
        Actions.RECORDING -> R.string.action_recording
        Actions.PRIVACY -> R.string.action_privacy
        else -> R.string.action_push
    }

    /** What a detector looks for. */
    fun kind(what: String): Int = when (what) {
        Seen.MOTION -> R.string.kind_motion
        Seen.PEOPLE -> R.string.kind_people
        Seen.VEHICLE -> R.string.kind_vehicle
        Seen.ANIMAL -> R.string.kind_animal
        Seen.FACE -> R.string.kind_face
        Seen.PACKAGE -> R.string.kind_package
        else -> R.string.kind_other
    }

    /** What is done when something is seen. */
    fun plan(task: String, kind: String): Int = when {
        kind == "always" -> R.string.plan_always
        task == Actions.RECORDING -> R.string.plan_recording
        task == Actions.EMAIL -> R.string.plan_email
        task == Actions.PUSH -> R.string.plan_push
        else -> R.string.plan_siren_on_alarm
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
        "unknown_number" -> R.string.problem_unknown_number
        "offline" -> R.string.problem_offline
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
