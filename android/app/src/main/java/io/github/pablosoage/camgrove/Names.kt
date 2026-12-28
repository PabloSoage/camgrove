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
        "screen_resolution" to R.string.set_screen_resolution,
        "screen_dwell" to R.string.set_screen_dwell,
        "screen_mouse" to R.string.set_screen_mouse,
        "screen_transparency" to R.string.set_screen_transparency,
        "screen_mute" to R.string.set_screen_mute,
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
        "spotlight_mode" to R.string.set_spotlight_mode,
        "spotlight_alarm" to R.string.set_spotlight_alarm,
        "spotlight_alarm_mode" to R.string.set_spotlight_alarm_mode,
        "spotlight_alarm_brightness" to R.string.set_spotlight_alarm_brightness,
        "spotlight_warmth" to R.string.set_spotlight_warmth,
        "pre_recording" to R.string.set_pre_recording,
        "pre_recording_seconds" to R.string.set_pre_recording_seconds,
        "pre_recording_battery" to R.string.set_pre_recording_battery,
        "battery_mode" to R.string.set_battery_mode,
        "rtsp" to R.string.set_rtsp,
        "onvif" to R.string.set_onvif,
        "rtmp" to R.string.set_rtmp,
        "http" to R.string.set_http,
        "https" to R.string.set_https,
        "mirror" to R.string.set_mirror,
        "flip" to R.string.set_flip,
        "anti_flicker" to R.string.set_anti_flicker,
        "less_noise" to R.string.set_less_noise,
        "gain_least" to R.string.set_gain_least,
        "gain_most" to R.string.set_gain_most,
        "shutter_least" to R.string.set_shutter_least,
        "shutter_most" to R.string.set_shutter_most,
        "backlight" to R.string.set_backlight,
        "backlight_level" to R.string.set_backlight_level,
        "dynamic_range_level" to R.string.set_dynamic_range_level,
        "white_balance" to R.string.set_white_balance,
        "white_red" to R.string.set_white_red,
        "white_blue" to R.string.set_white_blue,
        "day_light" to R.string.set_day_light,
        "day_light_bright" to R.string.set_day_light_bright,
        "day_light_dark" to R.string.set_day_light_dark,
        "night_light" to R.string.set_night_light,
        "night_light_bright" to R.string.set_night_light_bright,
        "night_light_dark" to R.string.set_night_light_dark,
        "night_color_light" to R.string.set_night_color_light,
        "night_color_light_bright" to R.string.set_night_color_light_bright,
        "night_color_light_dark" to R.string.set_night_color_light_dark,
        "name_place" to R.string.set_name_place,
        "time_place" to R.string.set_time_place,
        "watermark" to R.string.set_watermark,
        "text_background" to R.string.set_text_background,
        "spotlight_from" to R.string.set_spotlight_from,
        "spotlight_until" to R.string.set_spotlight_until,
        "spotlight_live" to R.string.set_spotlight_live,
        "spotlight_alarm_from" to R.string.set_spotlight_alarm_from,
        "spotlight_alarm_until" to R.string.set_spotlight_alarm_until,
        "recording_after" to R.string.set_recording_after,
        "recording_file" to R.string.set_recording_file,
        "keep_recordings" to R.string.set_keep_recordings,
        "main_codec" to R.string.set_main_codec,
        "sub_codec" to R.string.set_sub_codec,
        "mail_server" to R.string.set_mail_server,
        "mail_port" to R.string.set_mail_port,
        "mail_ssl" to R.string.set_mail_ssl,
        "mail_user" to R.string.set_mail_user,
        "mail_password" to R.string.set_mail_password,
        "mail_sender" to R.string.set_mail_sender,
        "mail_to_1" to R.string.set_mail_to_1,
        "mail_to_2" to R.string.set_mail_to_2,
        "mail_to_3" to R.string.set_mail_to_3,
        "mail_content" to R.string.set_mail_content,
        "mail_every" to R.string.set_mail_every,
        "push_every" to R.string.set_push_every,
        "time_zone" to R.string.set_time_zone,
        "date_format" to R.string.set_date_format,
        "hour_format" to R.string.set_hour_format,
        "clock_by_itself" to R.string.set_clock_by_itself,
        "clock_server" to R.string.set_clock_server,
        "summer_time" to R.string.set_summer_time,
        "summer_offset" to R.string.set_summer_offset,
        "summer_from_month" to R.string.set_summer_from_month,
        "summer_from_week" to R.string.set_summer_from_week,
        "summer_from_day" to R.string.set_summer_from_day,
        "summer_from_hour" to R.string.set_summer_from_hour,
        "summer_until_month" to R.string.set_summer_until_month,
        "summer_until_week" to R.string.set_summer_until_week,
        "summer_until_day" to R.string.set_summer_until_day,
        "summer_until_hour" to R.string.set_summer_until_hour,
        "restart" to R.string.set_restart,
        "restart_day" to R.string.set_restart_day,
        "restart_hour" to R.string.set_restart_hour,
        "update_by_itself" to R.string.set_update_by_itself,
        "login_lock" to R.string.set_login_lock,
        "login_tries" to R.string.set_login_tries,
        "login_lock_time" to R.string.set_login_lock_time,
        "dhcp" to R.string.set_dhcp,
        "ip" to R.string.set_ip,
        "ip_mask" to R.string.set_ip_mask,
        "ip_gateway" to R.string.set_ip_gateway,
        "dns_auto" to R.string.set_dns_auto,
        "dns_1" to R.string.set_dns_1,
        "dns_2" to R.string.set_dns_2,
        "http_port" to R.string.set_http_port,
        "https_port" to R.string.set_https_port,
        "rtsp_port" to R.string.set_rtsp_port,
        "rtmp_port" to R.string.set_rtmp_port,
        "onvif_port" to R.string.set_onvif_port,
        "router_ports" to R.string.set_router_ports,
        "domain" to R.string.set_domain,
        "domain_service" to R.string.set_domain_service,
        "domain_name" to R.string.set_domain_name,
        "domain_user" to R.string.set_domain_user,
        "domain_password" to R.string.set_domain_password,
        "ftp_server" to R.string.set_ftp_server,
        "ftp_port" to R.string.set_ftp_port,
        "ftp_anonymous" to R.string.set_ftp_anonymous,
        "ftp_user" to R.string.set_ftp_user,
        "ftp_password" to R.string.set_ftp_password,
        "ftp_folder" to R.string.set_ftp_folder,
        "ftp_folder_per_day" to R.string.set_ftp_folder_per_day,
        "ftp_file_size" to R.string.set_ftp_file_size,
        "ftp_every" to R.string.set_ftp_every,
        "ftp_only_secure" to R.string.set_ftp_only_secure,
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
        "outdoor" to R.string.choice_outdoor,
        "off" to R.string.choice_off,
        "backLight" to R.string.choice_backLight,
        "dynamicRange" to R.string.choice_dynamicRange,
        "until_full" to R.string.choice_until_full,
        "keep_all" to R.string.choice_keep_all,
        "top_left" to R.string.choice_top_left,
        "top_center" to R.string.choice_top_center,
        "top_right" to R.string.choice_top_right,
        "bottom_left" to R.string.choice_bottom_left,
        "bottom_center" to R.string.choice_bottom_center,
        "bottom_right" to R.string.choice_bottom_right,
        "elsewhere" to R.string.choice_elsewhere,
        "text_only" to R.string.choice_text_only,
        "picture" to R.string.choice_picture,
        "picture_only" to R.string.choice_picture_only,
        "video" to R.string.choice_video,
        "everyday" to R.string.choice_everyday,
        "Monday" to R.string.choice_Monday,
        "Tuesday" to R.string.choice_Tuesday,
        "Wednesday" to R.string.choice_Wednesday,
        "Thursday" to R.string.choice_Thursday,
        "Friday" to R.string.choice_Friday,
        "Saturday" to R.string.choice_Saturday,
        "Sunday" to R.string.choice_Sunday,
        "month_1" to R.string.choice_month_1,
        "month_2" to R.string.choice_month_2,
        "month_3" to R.string.choice_month_3,
        "month_4" to R.string.choice_month_4,
        "month_5" to R.string.choice_month_5,
        "month_6" to R.string.choice_month_6,
        "month_7" to R.string.choice_month_7,
        "month_8" to R.string.choice_month_8,
        "month_9" to R.string.choice_month_9,
        "month_10" to R.string.choice_month_10,
        "month_11" to R.string.choice_month_11,
        "month_12" to R.string.choice_month_12,
        "week_1" to R.string.choice_week_1,
        "week_2" to R.string.choice_week_2,
        "week_3" to R.string.choice_week_3,
        "week_4" to R.string.choice_week_4,
        "week_last" to R.string.choice_week_last,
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
        "video" -> R.string.section_video
        "exposure" -> R.string.section_exposure
        "text" -> R.string.section_text
        "mail" -> R.string.section_mail
        "push" -> R.string.section_push
        "clock" -> R.string.section_clock
        "summer" -> R.string.section_summer
        "upkeep" -> R.string.section_upkeep
        "screen" -> R.string.section_screen
        "login" -> R.string.section_login
        "network" -> R.string.section_network
        "domain" -> R.string.section_domain
        "ftp_server" -> R.string.section_ftp_server
        else -> R.string.settings
    }

    /** What has to be known of a section, if there is something. */
    fun about(section: String): Int? = when (section) {
        "exposure" -> R.string.about_exposure
        "mail" -> R.string.about_mail
        "summer" -> R.string.about_summer
        "login" -> R.string.about_login
        "screen" -> R.string.about_screen
        "network" -> R.string.about_network
        "access" -> R.string.about_access
        "domain" -> R.string.about_domain
        "ftp_server" -> R.string.about_ftp_server
        else -> null
    }

    fun page(name: String): Int = when (name) {
        "general" -> R.string.page_general
        "alerts" -> R.string.page_alerts
        "image" -> R.string.page_image
        "light" -> R.string.page_light
        "recording" -> R.string.page_recording
        "notices" -> R.string.page_notices
        "clock" -> R.string.page_clock
        "network" -> R.string.page_network
        else -> R.string.page_more
    }

    fun action(name: String): Int = when (name) {
        Actions.SIREN -> R.string.action_siren
        Actions.SPOTLIGHT -> R.string.action_spotlight
        Actions.EMAIL -> R.string.action_email
        Actions.SIREN_ON_ALARM -> R.string.action_siren_on_alarm
        Actions.RECORDING -> R.string.action_recording
        Actions.PRIVACY -> R.string.action_privacy
        Actions.BUZZER -> R.string.action_buzzer
        Actions.FTP -> R.string.action_ftp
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
        Seen.VISITOR -> R.string.kind_visitor
        Seen.CRY -> R.string.kind_cry
        else -> R.string.kind_other
    }

    /** What is done when something is seen. */
    fun plan(task: String, kind: String): Int = when {
        kind == "always" -> R.string.plan_always
        task == Actions.RECORDING -> R.string.plan_recording
        task == Actions.EMAIL -> R.string.plan_email
        task == Actions.PUSH -> R.string.plan_push
        task == Actions.BUZZER -> R.string.plan_buzzer
        task == Actions.FTP -> R.string.plan_ftp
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
        Seen.OTHER -> R.string.seen_other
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
