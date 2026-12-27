plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// All, or only one to be quicker while something is tried: -Pabi=x86_64
val abis = providers.gradleProperty("abi").orNull?.let { listOf(it) } ?: listOf("arm64-v8a", "armeabi-v7a", "x86_64")

android {
    namespace = "io.github.pablosoage.camgrove"
    // 37.1: the least that Compose 1.13 takes.
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "io.github.pablosoage.camgrove"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    // An APK for each processor: each phone only gets its own.
    splits {
        abi {
            isEnable = true
            reset()
            include(*abis.toTypedArray())
            isUniversalApk = false
        }
    }

    buildTypes {
        // Without signature: it is signed apart, where the key is. For the phone at hand there is `local`.
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
        create("local") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += "release"
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }
    buildFeatures { compose = true }
    lint {
        warningsAsErrors = false
        abortOnError = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material.icons.extended)
    // Phones compile the start of the app when it is installed, also out of a store.
    implementation(libs.androidx.profileinstaller)
    testImplementation(libs.junit)
}

// What is below the screens is in Rust: crates/android, built with cargo-ndk.
val windows = System.getProperty("os.name").lowercase().contains("windows")
val cargoHome = System.getenv("CARGO_HOME") ?: (System.getProperty("user.home") + "/.cargo")
val cargo = file("$cargoHome/bin/" + if (windows) "cargo.exe" else "cargo")

val buildRust = tasks.register<Exec>("buildRust") {
    group = "rust"
    description = "Builds what is below the screens, for every processor"
    workingDir = file("../..")
    val components = project.extensions.getByType<com.android.build.api.variant.ApplicationAndroidComponentsExtension>()
    environment("ANDROID_NDK_HOME", components.sdkComponents.ndkDirectory.get().asFile.absolutePath)
    // Apart from the programs of the computer, so that one does not throw away the work of the other.
    environment("CARGO_TARGET_DIR", file("../../target/android").absolutePath)
    listOf("android", "core", "baichuan").forEach {
        inputs.dir("../../crates/$it/src")
        inputs.file("../../crates/$it/Cargo.toml")
    }
    inputs.files("../../Cargo.lock", "../../Cargo.toml")
    inputs.property("abis", abis)
    outputs.dir("src/main/jniLibs")
    commandLine(
        listOf(if (cargo.exists()) cargo.absolutePath else "cargo", "ndk") + abis.flatMap { listOf("-t", it) } +
            listOf("--platform", "29", "-o", "android/app/src/main/jniLibs", "build", "--release", "-p", "camgrove-android"),
    )
}

tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("JniLibFolders")) dependsOn(buildRust)
}
